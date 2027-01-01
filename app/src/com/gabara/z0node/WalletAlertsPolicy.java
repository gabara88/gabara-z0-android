package com.gabara.z0node;

import java.math.BigDecimal;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * Pure-Java policy for the optional, private-by-default Z0 wallet alerts (v3.2.0).
 *
 * The Android layer ({@link WalletAlerts}) only owns the NotificationChannel and the
 * NotificationManager call; every text and dedupe decision lives here so the host tests
 * (tests/host/com/gabara/z0node/WalletAlertsPolicyTest.java and WalletAlertsDeliveryTest.java)
 * can prove it on a plain JDK.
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
 * v3.2.0 Phase 2 (alerts.md section 6.1) adds the pure delivery half: the bounded outbox
 * parser ({@link #parseOutbox}), the persisted delivered-id set ({@link DeliveredSet}), the
 * delivery cursor ({@link Progress}), the per-category toggle mapping, the outbox poller
 * orchestration ({@link #deliver} — duplicate prevention, disabled categories, permission
 * denied, locked/unlocked poster call) and the ack body builder ({@link #ackBody}). Nothing
 * here touches Android or the network: {@link NodeService}'s z0-alerts thread supplies the
 * HTTP transport and the poster ({@link WalletAlerts#post}).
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
    static final String KIND_MINING_REWARD = "mining_reward";
    static final String KIND_STAKING_REWARD = "staking_reward";
    static final String KIND_AUTOSTAKE_PROPOSAL = "autostake_proposal";
    static final String KIND_MONITOR_RECOVERED = "monitor_recovered";

    /**
     * The ten alert kinds, in notification-id order (NOTIF_ID_BASE + index). The six legacy
     * kinds keep indices 0..5 (ids 23000..23005) so existing notifications never move; the
     * Phase 2 kinds are 23006..23009. The order matches dashboard/src/alerts.rs ALL_KINDS.
     */
    static final String[] KINDS = {
            KIND_DEPOSIT, KIND_MINING_MATURE, KIND_STAKING_MATURE,
            KIND_BOND_CONFIRMED, KIND_BOND_FAILED, KIND_MONITOR_FAILED,
            KIND_MINING_REWARD, KIND_STAKING_REWARD, KIND_AUTOSTAKE_PROPOSAL, KIND_MONITOR_RECOVERED
    };

    /** Dashboard route hash a notification tap opens (Settings -> Alerts). */
    static final String ALERT_ROUTE = "#/settings/alerts";

    /** Delivery bounds (alerts.md sections 5.1, 5.2 and 6.1). */
    static final int OUTBOX_DEFAULT_LIMIT = 16;
    static final int OUTBOX_MAX_EVENTS = 64;
    static final int DELIVERED_IDS_MAX = 256;
    static final long ACK_MAX_SEQ = 1000000000L;
    static final int ACK_MAX_DELIVERED = 128;
    static final int ACK_MAX_DUPLICATES = 1000;
    static final int AMOUNT_MAX_CHARS = 40;
    static final int EVENT_ID_MAX_CHARS = 160;
    static final int EVENT_KIND_MAX_CHARS = 64;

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
        if (KIND_MINING_REWARD.equals(kind)) return "Mining reward received";
        if (KIND_STAKING_REWARD.equals(kind)) return "Staking reward received";
        if (KIND_AUTOSTAKE_PROPOSAL.equals(kind)) return "Automatic staking proposal ready";
        if (KIND_MONITOR_RECOVERED.equals(kind)) return "Balance monitoring restored";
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
            if (KIND_MINING_REWARD.equals(kind)) return "Mining reward received. Unlock Gabara Z0 to view details.";
            if (KIND_STAKING_REWARD.equals(kind)) return "Staking reward received. Unlock Gabara Z0 to view details.";
            if (KIND_AUTOSTAKE_PROPOSAL.equals(kind)) return "Automatic staking proposal ready. Unlock Gabara Z0 to view details.";
            if (KIND_MONITOR_RECOVERED.equals(kind)) return "Balance monitoring restored. Unlock Gabara Z0 to view details.";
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

    // ---------------------------------------------------------------------------------------
    // v3.2.0 Phase 2: outbox delivery policy (alerts.md section 6.1)
    // ---------------------------------------------------------------------------------------

    /**
     * Always-generic content for the notification's public version ({@code setPublicVersion}):
     * locked text, never the unlocked detail. Any system surface that shows the public version
     * (or a "hide sensitive content" lock-screen setting) therefore gets only the fixed title
     * and a kind-only sentence. Null for a null alert or an unknown kind.
     */
    static Content publicVersion(Alert a) {
        return build(a, true, true);
    }

    /** One deliverable outbox record as returned by {@code GET /api/alerts/outbox}. */
    static final class OutboxEvent {
        long seq;
        String id;
        String kind;
        long at;
        /** Display amount string (e.g. "25", "0.5"); null when the kind carries no amount. */
        String amountZ0;
    }

    /** Parsed {@code GET /api/alerts/outbox} reply (only the documented fields are read). */
    static final class Outbox {
        long seq;
        long ackedSeq;
        boolean notifications;
        /** Per-kind category toggles aligned with {@link #KINDS}; absent/non-boolean -> true. */
        boolean[] categories;
        String permission;
        boolean systemBlocked;
        ArrayList<OutboxEvent> events;
        boolean more;
        long trimmedBelow;
        /** Events entries the parser dropped as invalid (blank id, bad seq/at) — counted as skippedInvalid. */
        int droppedInvalid;
    }

    /**
     * Parse a {@code GET /api/alerts/outbox} JSON body with the strict bounded {@link NodeRpcJson}
     * reader. Returns null when the text is malformed, not a JSON object, or {@code ok} is not
     * true. Only the whitelisted fields are read: {@code seq, after, limit, notifications,
     * categories, permission, system_blocked, acked_seq, trimmed_below, more} and per event
     * {@code seq, id, kind, at, amount_z0} — any other member (title, body, detail, …) is
     * ignored. Events with a non-integral/out-of-range {@code seq} or {@code at}, a blank or
     * control-character / over-long {@code id} are dropped and counted in
     * {@link Outbox#droppedInvalid}; an unknown {@code kind} is KEPT so {@link #deliver} can
     * count it as skippedUnknown. {@code amountZ0} is kept verbatim as a display string capped
     * at {@link #AMOUNT_MAX_CHARS} characters (control characters stripped). At most
     * {@link #OUTBOX_MAX_EVENTS} events are read; a longer list forces {@code more = true} so
     * the caller does not skip past the unread entries.
     */
    static Outbox parseOutbox(String json) {
        Object top;
        try {
            top = NodeRpcJson.parse(json);
        } catch (Throwable t) {
            return null;
        }
        if (!(top instanceof Map)) return null;
        Map<?, ?> m = (Map<?, ?>) top;
        if (!Boolean.TRUE.equals(m.get("ok"))) return null;
        Outbox out = new Outbox();
        Long seq = asLong(m.get("seq"), 0L, ACK_MAX_SEQ);
        out.seq = seq == null ? 0L : seq.longValue();
        Long acked = asLong(m.get("acked_seq"), 0L, ACK_MAX_SEQ);
        out.ackedSeq = acked == null ? 0L : acked.longValue();
        out.notifications = Boolean.TRUE.equals(m.get("notifications"));
        out.more = Boolean.TRUE.equals(m.get("more"));
        Long tb = asLong(m.get("trimmed_below"), 0L, Long.MAX_VALUE);
        out.trimmedBelow = tb == null ? 0L : tb.longValue();
        out.permission = normalizePermission(m.get("permission"));
        out.systemBlocked = Boolean.TRUE.equals(m.get("system_blocked"));
        out.events = new ArrayList<OutboxEvent>();
        out.categories = new boolean[KINDS.length];
        Object cats = m.get("categories");
        Map<?, ?> catMap = cats instanceof Map ? (Map<?, ?>) cats : null;
        for (int i = 0; i < KINDS.length; i++) {
            // Absent categories object, missing key or non-boolean value -> enabled (default ON).
            boolean on = true;
            if (catMap != null) {
                Object v = catMap.get(KINDS[i]);
                if (v instanceof Boolean) on = ((Boolean) v).booleanValue();
            }
            out.categories[i] = on;
        }
        Object ev = m.get("events");
        if (ev instanceof List) {
            List<?> list = (List<?>) ev;
            if (list.size() > OUTBOX_MAX_EVENTS) out.more = true;
            int n = 0;
            for (Object item : list) {
                if (n >= OUTBOX_MAX_EVENTS) break;
                n++;
                if (!(item instanceof Map)) {
                    out.droppedInvalid++;
                    continue;
                }
                Map<?, ?> em = (Map<?, ?>) item;
                Long eseq = asLong(em.get("seq"), 1L, ACK_MAX_SEQ);
                Long eat = asLong(em.get("at"), 0L, Long.MAX_VALUE);
                String id = em.get("id") instanceof String ? sanitizeEventId((String) em.get("id")) : "";
                if (eseq == null || eat == null || id.isEmpty()) {
                    out.droppedInvalid++;
                    continue;
                }
                String kind = em.get("kind") instanceof String ? ((String) em.get("kind")).trim() : "";
                if (kind.length() > EVENT_KIND_MAX_CHARS) {
                    out.droppedInvalid++;
                    continue;
                }
                String amt = em.get("amount_z0") instanceof String ? sanitizeAmount((String) em.get("amount_z0")) : null;
                OutboxEvent e = new OutboxEvent();
                e.seq = eseq.longValue();
                e.id = id;
                e.kind = kind;
                e.at = eat.longValue();
                e.amountZ0 = amt;
                out.events.add(e);
            }
        }
        return out;
    }

    /** True when the outbox categories object enables {@code kind} (unknown/absent -> true). */
    static boolean categoryEnabled(Outbox out, String kind) {
        if (out == null || out.categories == null) return true;
        int i = kindIndex(kind);
        if (i < 0 || i >= out.categories.length) return true;
        return out.categories[i];
    }

    /**
     * Persisted set of already-delivered event ids (SharedPreferences-backed by NodeService),
     * ordered oldest first and capped at {@link #DELIVERED_IDS_MAX} ids. It is the second dedupe
     * guard beside the cursor: an outbox page that is re-served after a lost cursor or a crash
     * can never post the same event id twice. Ids are opaque dedupe keys (never amounts).
     */
    static final class DeliveredSet {
        private final LinkedHashSet<String> ids = new LinkedHashSet<String>();

        /** Parse the newline-separated stored value; blanks, control/over-long ids and dupes are ignored. */
        static DeliveredSet parse(String stored) {
            DeliveredSet set = new DeliveredSet();
            if (stored == null || stored.isEmpty()) return set;
            String[] parts = stored.split("\n");
            for (int i = 0; i < parts.length; i++) {
                String raw = parts[i] == null ? "" : parts[i];
                if (raw.endsWith("\r")) raw = raw.substring(0, raw.length() - 1);
                String id = sanitizeEventId(raw);
                if (id.isEmpty() || set.ids.contains(id)) continue;
                set.ids.add(id);
            }
            set.trimToCap();
            return set;
        }

        String serialize() {
            StringBuilder sb = new StringBuilder();
            boolean first = true;
            for (String id : ids) {
                if (!first) sb.append('\n');
                sb.append(id);
                first = false;
            }
            return sb.toString();
        }

        boolean contains(String id) {
            return id != null && !id.isEmpty() && ids.contains(id);
        }

        /** Add an id as the newest entry; false when null/blank or already present. */
        boolean add(String id) {
            String clean = sanitizeEventId(id);
            if (clean.isEmpty() || ids.contains(clean)) return false;
            ids.add(clean);
            trimToCap();
            return true;
        }

        int size() {
            return ids.size();
        }

        void clear() {
            ids.clear();
        }

        private void trimToCap() {
            while (ids.size() > DELIVERED_IDS_MAX) {
                String oldest = ids.iterator().next();
                ids.remove(oldest);
            }
        }
    }

    /** Delivery cursor persisted across service/app restarts. */
    static final class Progress {
        /** Highest outbox seq the poller has processed (sent as {@code after}). */
        long lastSeq;
        /** Highest cursor acknowledged by the dashboard (locally mirrored). */
        long ackedSeq;
    }

    /** Posts one notification and returns its notification id, or &lt; 0 when it was not posted. */
    interface Poster {
        int post(Alert a, boolean screenLocked, boolean permissionGranted);
    }

    /** What one {@link #deliver} pass did (counters for the ack body and the poll cadence). */
    static final class PollResult {
        int posted;
        int skippedDuplicate;
        int skippedDisabled;
        int skippedUnknown;
        int skippedInvalid;
        long nextSeq;
        long ackedSeq;
        final ArrayList<Long> deliveredSeqs = new ArrayList<Long>();
        boolean needAck;
    }

    /**
     * Decide and post one outbox page (alerts.md sections 5-6.3).
     *
     * Events are processed in order; every event with {@code seq <= progress.lastSeq} is skipped
     * (already processed on an earlier poll: a re-served or replayed page never posts again).
     * For each newer event:
     * <ul>
     * <li>unknown kind -> {@code skippedUnknown}, cursor advances;</li>
     * <li>category disabled in the outbox {@code categories} -> {@code skippedDisabled}, cursor
     *     advances (defense in depth: the dashboard already filters disabled categories; a later
     *     re-enable never retro-posts it because the cursor moved past the seq);</li>
     * <li>id already in {@code delivered} -> {@code skippedDuplicate}, never posted;</li>
     * <li>not allowed to post (permission denied / system blocked) -> no post, no delivered id,
     *     cursor and ack cursor advance: the event stays in the dashboard's in-app history only
     *     and is never retro-posted after a later permission grant;</li>
     * <li>otherwise {@code poster.post(alert, screenLocked, true)}: id &gt;= 0 -> posted,
     *     delivered id + seq recorded, ack cursor advances; id &lt; 0 -> not delivered (never
     *     counted as a system alert), the cursor still advances so the event is not retried.</li>
     * </ul>
     * Cursor: with {@code out.more} the cursor stops at the last processed event so the next
     * poll fetches the rest from there; otherwise it jumps to {@code out.seq} (passing over
     * disabled-category, unknown and duplicate seqs, which are then never delivered late). When
     * the page is complete and no post failed, the ack cursor follows the cursor so nothing
     * skipped stays "pending". {@code needAck} is true when a seq was delivered or the cursor
     * moved past the acked cursor.
     *
     * Bounded retention (alerts.md sections 6.3 and 10): when the cursor is older than the
     * retained outbox window ({@code progress.lastSeq < out.trimmedBelow - 1}) the events before
     * {@code trimmed_below} were trimmed. The backlog is then dropped, never replayed: the cursor
     * and ack cursor jump to the server's issued {@code out.seq} and nothing is posted (the
     * in-app history keeps those events; the jump is acknowledged so nothing stays pending).
     *
     * Server sequence regression: when {@code out.seq < progress.lastSeq} (run/alerts.json was
     * reset after corruption, or replaced by an older copy) the local cursor and ack mirror are
     * rewound to the server's own ack cursor {@code out.ackedSeq} so the new events are not
     * skipped forever; the delivered-id set still blocks any duplicate post.
     */
    static PollResult deliver(Outbox out, DeliveredSet delivered, Progress progress,
                              boolean permissionGranted, boolean screenLocked, Poster poster) {
        PollResult r = new PollResult();
        if (out == null || delivered == null || progress == null) {
            r.nextSeq = progress == null ? 0L : progress.lastSeq;
            r.ackedSeq = progress == null ? 0L : progress.ackedSeq;
            return r;
        }
        r.skippedInvalid = out.droppedInvalid;
        long last = progress.lastSeq;
        long acked = progress.ackedSeq;
        // Server sequence regression: run/alerts.json was reset (corruption) or replaced by an
        // older copy, so the server's issued seq is below the local cursor. Rewind to the server's
        // own ack cursor so seq 1.. of the reset state are not skipped forever; the delivered-id
        // set still blocks any duplicate post.
        boolean serverRewound = out.seq < last;
        if (serverRewound) {
            last = Math.min(out.ackedSeq, out.seq);
            if (acked > last) acked = last;
            progress.ackedSeq = acked;
        }
        // Bounded retention (alerts.md section 6.3): the cursor is older than the retained outbox
        // window (after < trimmed_below - 1), so the events before trimmed_below were trimmed.
        // Drop the backlog (old events are never replayed) and jump to the server's issued seq;
        // the in-app history keeps them and the jump is acknowledged so nothing stays pending.
        if (out.trimmedBelow > 1 && last < out.trimmedBelow - 1) {
            long jumped = Math.max(last, out.seq);
            progress.lastSeq = jumped;
            if (jumped > progress.ackedSeq) progress.ackedSeq = jumped;
            r.nextSeq = progress.lastSeq;
            r.ackedSeq = progress.ackedSeq;
            r.needAck = !r.deliveredSeqs.isEmpty() || r.nextSeq > progress.ackedSeq;
            return r;
        }
        long next = last;
        boolean postFailed = false;
        for (int i = 0; i < out.events.size(); i++) {
            OutboxEvent e = out.events.get(i);
            if (e == null || e.seq <= last) continue;
            if (e.seq > next) next = e.seq;
            if (!isKnownKind(e.kind)) {
                r.skippedUnknown++;
                continue;
            }
            if (!categoryEnabled(out, e.kind)) {
                r.skippedDisabled++;
                continue;
            }
            if (delivered.contains(e.id)) {
                r.skippedDuplicate++;
                if (e.seq > acked) acked = e.seq;
                continue;
            }
            if (!permissionGranted) {
                // In-app history only: nothing is posted and nothing is recorded as delivered.
                if (e.seq > acked) acked = e.seq;
                continue;
            }
            int notifId = poster == null ? -1 : poster.post(new Alert(e.id, e.kind, e.at, e.amountZ0), screenLocked, true);
            if (notifId >= 0) {
                r.posted++;
                delivered.add(e.id);
                r.deliveredSeqs.add(Long.valueOf(e.seq));
                if (e.seq > acked) acked = e.seq;
            } else {
                postFailed = true;
            }
        }
        long nextSeq = out.more ? next : Math.max(last, Math.max(out.seq, next));
        if (!out.more && !postFailed && nextSeq > acked) {
            // Complete page and nothing failed to post: everything up to the server cursor was
            // processed (disabled categories, unknown kinds and duplicates included), so the ack
            // cursor can follow the cursor and no skipped event stays pending.
            acked = nextSeq;
        }
        progress.lastSeq = nextSeq;
        if (acked > progress.ackedSeq) progress.ackedSeq = acked;
        r.nextSeq = progress.lastSeq;
        r.ackedSeq = progress.ackedSeq;
        r.needAck = !r.deliveredSeqs.isEmpty() || r.nextSeq > progress.ackedSeq
                || (serverRewound && r.nextSeq > out.ackedSeq);
        return r;
    }

    /**
     * Build the {@code POST /api/alerts/ack} JSON body: only integer seqs and enum strings —
     * never an amount, an event id, a token or any event text. {@code delivered} is deduplicated,
     * clamped to 1..{@link #ACK_MAX_SEQ} and capped at {@link #ACK_MAX_DELIVERED} entries;
     * {@code duplicates} is clamped to 0..{@link #ACK_MAX_DUPLICATES}.
     */
    static String ackBody(long ackedSeq, List<Long> deliveredSeqs, String permission, boolean systemBlocked, int duplicates) {
        long a = ackedSeq < 0 ? 0L : Math.min(ackedSeq, ACK_MAX_SEQ);
        int dup = duplicates < 0 ? 0 : Math.min(duplicates, ACK_MAX_DUPLICATES);
        LinkedHashSet<Long> uniq = new LinkedHashSet<Long>();
        if (deliveredSeqs != null) {
            for (int i = 0; i < deliveredSeqs.size(); i++) {
                Long s = deliveredSeqs.get(i);
                if (s == null) continue;
                long v = s.longValue();
                if (v < 1 || v > ACK_MAX_SEQ) continue;
                if (uniq.size() >= ACK_MAX_DELIVERED) break;
                uniq.add(Long.valueOf(v));
            }
        }
        StringBuilder sb = new StringBuilder();
        sb.append("{\"acked_seq\":").append(a).append(",\"delivered\":[");
        boolean first = true;
        for (Long v : uniq) {
            if (!first) sb.append(',');
            sb.append(v.longValue());
            first = false;
        }
        sb.append("],\"permission\":\"").append(normalizeAckPermission(permission))
                .append("\",\"system_blocked\":").append(systemBlocked ? "true" : "false")
                .append(",\"duplicates\":").append(dup).append('}');
        return sb.toString();
    }

    /** {@code /api/alerts/outbox?after=N&limit=M} with the cursor and limit clamped to the API bounds. */
    static String outboxPath(long after, int limit) {
        long a = after < 0 ? 0L : Math.min(after, ACK_MAX_SEQ);
        int l = limit < 1 ? 1 : (limit > OUTBOX_MAX_EVENTS ? OUTBOX_MAX_EVENTS : limit);
        return "/api/alerts/outbox?after=" + a + "&limit=" + l;
    }

    /** "granted" | "unknown" | "denied" (fail closed: anything unrecognised is "denied"). */
    private static String normalizeAckPermission(String permission) {
        String p = permission == null ? "" : permission.trim().toLowerCase(Locale.ROOT);
        if (p.equals("granted")) return "granted";
        if (p.equals("unknown")) return "unknown";
        return "denied";
    }

    /** Whitelist permission value from the outbox reply: granted | denied | unknown (default unknown). */
    private static String normalizePermission(Object v) {
        if (v instanceof String) {
            String s = ((String) v).trim().toLowerCase(Locale.ROOT);
            if (s.equals("granted") || s.equals("denied") || s.equals("unknown")) return s;
        }
        return "unknown";
    }

    /** Event id: trimmed, no control characters/whitespace inside, length-capped; "" when invalid. */
    private static String sanitizeEventId(String raw) {
        if (raw == null) return "";
        String t = raw.trim();
        if (t.isEmpty() || t.length() > EVENT_ID_MAX_CHARS) return "";
        for (int i = 0; i < t.length(); i++) {
            char ch = t.charAt(i);
            if (ch <= 0x20 || ch == 0x7f) return "";
        }
        return t;
    }

    /** Display amount: control characters stripped, trimmed, capped; null when nothing remains. */
    private static String sanitizeAmount(String raw) {
        if (raw == null) return null;
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < raw.length() && sb.length() < AMOUNT_MAX_CHARS; i++) {
            char ch = raw.charAt(i);
            if (ch < 0x20 || ch == 0x7f) continue;
            sb.append(ch);
        }
        String t = sb.toString().trim();
        if (t.length() > AMOUNT_MAX_CHARS) t = t.substring(0, AMOUNT_MAX_CHARS).trim();
        return t.isEmpty() ? null : t;
    }

    /** Integral JSON number (Long, Integer or integral finite Double) within [min, max], else null. */
    private static Long asLong(Object o, long min, long max) {
        long v;
        if (o instanceof Long) {
            v = ((Long) o).longValue();
        } else if (o instanceof Integer) {
            v = ((Integer) o).longValue();
        } else if (o instanceof Double) {
            double d = ((Double) o).doubleValue();
            if (Double.isNaN(d) || Double.isInfinite(d) || d != Math.floor(d) || Math.abs(d) > 9.007199254740992E15) return null;
            v = (long) d;
        } else {
            return null;
        }
        if (v < min || v > max) return null;
        return Long.valueOf(v);
    }
}
