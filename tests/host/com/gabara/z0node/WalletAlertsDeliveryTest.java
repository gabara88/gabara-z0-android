package com.gabara.z0node;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Host tests for the v3.2.0 Phase 2 alert delivery policy in WalletAlertsPolicy (pure Java, no
 * Android needed): outbox JSON parsing (strict whitelist, bounds, malformed replies), the
 * delivered-id set and its cap/round trip, per-category toggles, duplicate prevention across
 * restarts (cursor + delivered ids), locked vs unlocked content and public version, permission
 * denied (in-app only, never retro-posted), poster failure, cursor/more semantics, the bounded
 * retention jump (after < trimmed_below - 1 drops the backlog and jumps to out.seq), the server
 * sequence-regression rewind (run/alerts.json reset after corruption) and the ack body (numbers
 * and enum strings only). Run with tests/host/run_java_tests.sh.
 */
public class WalletAlertsDeliveryTest {
    static int pass = 0, fail = 0;

    static void check(String name, boolean ok) {
        if (ok) {
            pass++;
            System.out.println("ok   - " + name);
        } else {
            fail++;
            System.out.println("FAIL - " + name);
        }
    }

    static void eq(String name, Object want, Object got) {
        boolean ok = want == null ? got == null : want.equals(got);
        if (ok) {
            pass++;
            System.out.println("ok   - " + name);
        } else {
            fail++;
            System.out.println("FAIL - " + name + " (want " + want + ", got " + got + ")");
        }
    }

    // ------------------------------------------------------------------ fixtures

    static String ev(long seq, String id, String kind, long at, String amountJson) {
        return "{\"seq\":" + seq + ",\"id\":" + (id == null ? "null" : "\"" + id + "\"") + ",\"kind\":\"" + kind
                + "\",\"at\":" + at + ",\"amount_z0\":" + (amountJson == null ? "null" : "\"" + amountJson + "\"") + "}";
    }

    static String evRawSeq(String seqJson, String id, String kind, String atJson, String amountJson) {
        return "{\"seq\":" + seqJson + ",\"id\":" + (id == null ? "null" : "\"" + id + "\"") + ",\"kind\":" + (kind == null ? "null" : "\"" + kind + "\"")
                + ",\"at\":" + atJson + ",\"amount_z0\":" + (amountJson == null ? "null" : amountJson) + "}";
    }

    static final String ALL_ON = "{\"deposit\":true,\"mining_mature\":true,\"staking_mature\":true,\"bond_confirmed\":true,"
            + "\"bond_failed\":true,\"monitor_failed\":true,\"mining_reward\":true,\"staking_reward\":true,"
            + "\"autostake_proposal\":true,\"monitor_recovered\":true}";

    static String outbox(long seq, long acked, boolean notifications, String categoriesJson, boolean more, long trimmedBelow, String... events) {
        StringBuilder sb = new StringBuilder();
        sb.append("{\"ok\":true,\"seq\":").append(seq).append(",\"after\":0,\"limit\":16,\"notifications\":").append(notifications);
        if (categoriesJson != null) sb.append(",\"categories\":").append(categoriesJson);
        sb.append(",\"permission\":\"granted\",\"system_blocked\":false,\"acked_seq\":").append(acked)
                .append(",\"trimmed_below\":").append(trimmedBelow).append(",\"more\":").append(more).append(",\"events\":[");
        for (int i = 0; i < events.length; i++) {
            if (i > 0) sb.append(',');
            sb.append(events[i]);
        }
        return sb.append("]}").toString();
    }

    static final class FakePoster implements WalletAlertsPolicy.Poster {
        final ArrayList<String> attemptedIds = new ArrayList<String>();
        final ArrayList<String> postedIds = new ArrayList<String>();
        final ArrayList<String> postedKinds = new ArrayList<String>();
        final ArrayList<String> postedAmounts = new ArrayList<String>();
        final ArrayList<Long> postedAts = new ArrayList<Long>();
        final ArrayList<Boolean> lockedFlags = new ArrayList<Boolean>();
        final ArrayList<Boolean> permFlags = new ArrayList<Boolean>();
        int failOnCall = -1; // 1-based call number that returns -1 (null notification id)
        int calls = 0;

        public int post(WalletAlertsPolicy.Alert a, boolean screenLocked, boolean permissionGranted) {
            calls++;
            attemptedIds.add(a.id);
            if (calls == failOnCall) return -1;
            postedIds.add(a.id);
            postedKinds.add(a.kind);
            postedAmounts.add(a.amountZ0);
            postedAts.add(Long.valueOf(a.at));
            lockedFlags.add(Boolean.valueOf(screenLocked));
            permFlags.add(Boolean.valueOf(permissionGranted));
            return WalletAlertsPolicy.notificationId(a.kind);
        }

        int posted() {
            return postedIds.size();
        }
    }

    static WalletAlertsPolicy.Progress prog(long last, long acked) {
        WalletAlertsPolicy.Progress p = new WalletAlertsPolicy.Progress();
        p.lastSeq = last;
        p.ackedSeq = acked;
        return p;
    }

    // ------------------------------------------------------------------ parseOutbox

    static void testParseOutboxValid() {
        String json = "{\"ok\":true,\"seq\":42,\"after\":12,\"limit\":16,\"notifications\":true,"
                + "\"categories\":{\"deposit\":true,\"mining_mature\":false,\"staking_mature\":true,\"bond_confirmed\":true,"
                + "\"bond_failed\":true,\"monitor_failed\":true,\"mining_reward\":true,\"staking_reward\":true,"
                + "\"autostake_proposal\":true,\"monitor_recovered\":true},\"permission\":\"granted\",\"system_blocked\":false,"
                + "\"acked_seq\":12,\"trimmed_below\":1,\"more\":false,\"events\":["
                + ev(13, "autostake_proposal:intent:7", "autostake_proposal", 1700000000L, "100") + ","
                + ev(14, "monitor_failed:1:disconnected", "monitor_failed", 1700000001L, null) + "]}";
        WalletAlertsPolicy.Outbox out = WalletAlertsPolicy.parseOutbox(json);
        check("parse valid: parsed", out != null);
        eq("parse valid: seq", 42L, out.seq);
        eq("parse valid: acked_seq", 12L, out.ackedSeq);
        check("parse valid: notifications true", out.notifications);
        check("parse valid: more false", !out.more);
        eq("parse valid: trimmed_below", 1L, out.trimmedBelow);
        eq("parse valid: permission", "granted", out.permission);
        check("parse valid: system_blocked false", !out.systemBlocked);
        eq("parse valid: ten categories", 10, out.categories.length);
        check("parse valid: deposit category on", out.categories[WalletAlertsPolicy.kindIndex("deposit")]);
        check("parse valid: mining_mature category off", !out.categories[WalletAlertsPolicy.kindIndex("mining_mature")]);
        check("parse valid: monitor_recovered category on", out.categories[WalletAlertsPolicy.kindIndex("monitor_recovered")]);
        eq("parse valid: two events", 2, out.events.size());
        eq("parse valid: droppedInvalid zero", 0, out.droppedInvalid);
        WalletAlertsPolicy.OutboxEvent e0 = out.events.get(0);
        eq("parse valid: event0 seq", 13L, e0.seq);
        eq("parse valid: event0 id", "autostake_proposal:intent:7", e0.id);
        eq("parse valid: event0 kind", "autostake_proposal", e0.kind);
        eq("parse valid: event0 at", 1700000000L, e0.at);
        eq("parse valid: event0 amount", "100", e0.amountZ0);
        WalletAlertsPolicy.OutboxEvent e1 = out.events.get(1);
        eq("parse valid: event1 id", "monitor_failed:1:disconnected", e1.id);
        eq("parse valid: event1 amount null", null, e1.amountZ0);
        check("parse valid: categoryEnabled deposit", WalletAlertsPolicy.categoryEnabled(out, "deposit"));
        check("parse valid: categoryEnabled mining_mature is off", !WalletAlertsPolicy.categoryEnabled(out, "mining_mature"));
        check("parse valid: categoryEnabled unknown kind is true", WalletAlertsPolicy.categoryEnabled(out, "bogus"));
        check("parse valid: categoryEnabled null kind is true", WalletAlertsPolicy.categoryEnabled(out, null));
        check("parse valid: categoryEnabled null outbox is true", WalletAlertsPolicy.categoryEnabled(null, "deposit"));

        // Integral numbers arriving as Double (JSON "42.0") are accepted like NodeRpcJson.integral.
        String dbl = "{\"ok\":true,\"seq\":42.0,\"acked_seq\":12.0,\"trimmed_below\":1.0,\"notifications\":true,"
                + "\"events\":[{\"seq\":13.0,\"id\":\"deposit:1:aa\",\"kind\":\"deposit\",\"at\":1700000000.0,\"amount_z0\":\"25\"}]}";
        WalletAlertsPolicy.Outbox od = WalletAlertsPolicy.parseOutbox(dbl);
        check("parse integral doubles: parsed", od != null);
        eq("parse integral doubles: seq", 42L, od.seq);
        eq("parse integral doubles: event seq", 13L, od.events.get(0).seq);
        eq("parse integral doubles: event at", 1700000000L, od.events.get(0).at);
        eq("parse integral doubles: amount", "25", od.events.get(0).amountZ0);

        // Unknown kind is kept (deliver() counts it skippedUnknown); extra fields are ignored.
        String unknown = "{\"ok\":true,\"seq\":2,\"notifications\":true,\"more\":true,\"permission\":\"granted\",\"system_blocked\":true,"
                + "\"events\":[{\"seq\":1,\"id\":\"future_kind:9:abcd\",\"kind\":\"future_kind\",\"at\":5,\"amount_z0\":\"7\",\"title\":\"Secret title\",\"body\":\"x\",\"detail\":\"y\"}]}";
        WalletAlertsPolicy.Outbox ou = WalletAlertsPolicy.parseOutbox(unknown);
        check("parse unknown kind: parsed", ou != null);
        eq("parse unknown kind: event kept", 1, ou.events.size());
        eq("parse unknown kind: kind kept verbatim", "future_kind", ou.events.get(0).kind);
        eq("parse unknown kind: amount read", "7", ou.events.get(0).amountZ0);
        check("parse unknown kind: more true", ou.more);
        check("parse unknown kind: system_blocked true", ou.systemBlocked);
        eq("parse unknown kind: permission granted", "granted", ou.permission);
    }

    static void testParseOutboxMalformed() {
        eq("parse malformed: null text", null, WalletAlertsPolicy.parseOutbox(null));
        eq("parse malformed: empty text", null, WalletAlertsPolicy.parseOutbox(""));
        eq("parse malformed: garbage", null, WalletAlertsPolicy.parseOutbox("not json"));
        eq("parse malformed: array", null, WalletAlertsPolicy.parseOutbox("[]"));
        eq("parse malformed: string", null, WalletAlertsPolicy.parseOutbox("\"ok\""));
        eq("parse malformed: ok false", null, WalletAlertsPolicy.parseOutbox("{\"ok\":false,\"events\":[]}"));
        eq("parse malformed: missing ok", null, WalletAlertsPolicy.parseOutbox("{\"seq\":1,\"events\":[]}"));
        eq("parse malformed: ok string true", null, WalletAlertsPolicy.parseOutbox("{\"ok\":\"true\"}"));
        eq("parse malformed: ok 1", null, WalletAlertsPolicy.parseOutbox("{\"ok\":1}"));
        eq("parse malformed: trailing text", null, WalletAlertsPolicy.parseOutbox("{\"ok\":true} trailing"));
        eq("parse malformed: truncated", null, WalletAlertsPolicy.parseOutbox("{\"ok\":true,\"events\":["));
        eq("parse malformed: empty object", null, WalletAlertsPolicy.parseOutbox("{}"));

        WalletAlertsPolicy.Outbox out = WalletAlertsPolicy.parseOutbox("{\"ok\":true}");
        check("parse minimal: ok true only is accepted", out != null);
        eq("parse minimal: seq defaults 0", 0L, out.seq);
        eq("parse minimal: acked_seq defaults 0", 0L, out.ackedSeq);
        check("parse minimal: notifications defaults false", !out.notifications);
        check("parse minimal: more defaults false", !out.more);
        eq("parse minimal: trimmed_below defaults 0", 0L, out.trimmedBelow);
        eq("parse minimal: permission defaults unknown", "unknown", out.permission);
        check("parse minimal: system_blocked defaults false", !out.systemBlocked);
        eq("parse minimal: events empty", 0, out.events.size());
        eq("parse minimal: categories length 10", 10, out.categories.length);
        boolean allOn = true;
        for (int i = 0; i < out.categories.length; i++) allOn = allOn && out.categories[i];
        check("parse minimal: categories absent means all on", allOn);
        eq("parse minimal: droppedInvalid zero", 0, out.droppedInvalid);
    }

    static void testParseOutboxCategoriesDefaults() {
        WalletAlertsPolicy.Outbox a = WalletAlertsPolicy.parseOutbox("{\"ok\":true,\"events\":[]}");
        boolean allOn = true;
        for (int i = 0; i < a.categories.length; i++) allOn = allOn && a.categories[i];
        check("categories absent: all ten on", allOn);

        WalletAlertsPolicy.Outbox b = WalletAlertsPolicy.parseOutbox("{\"ok\":true,\"categories\":true,\"events\":[]}");
        boolean allOnB = true;
        for (int i = 0; i < b.categories.length; i++) allOnB = allOnB && b.categories[i];
        check("categories non-object: defaults all on", allOnB);

        WalletAlertsPolicy.Outbox c = WalletAlertsPolicy.parseOutbox("{\"ok\":true,\"categories\":{\"deposit\":false,\"bond_failed\":\"no\",\"staking_mature\":0,\"monitor_recovered\":false,\"unknown_kind\":false},\"events\":[]}");
        check("categories partial: deposit false", !WalletAlertsPolicy.categoryEnabled(c, "deposit"));
        check("categories partial: bond_failed non-boolean stays on", WalletAlertsPolicy.categoryEnabled(c, "bond_failed"));
        check("categories partial: staking_mature non-boolean stays on", WalletAlertsPolicy.categoryEnabled(c, "staking_mature"));
        check("categories partial: monitor_recovered false", !WalletAlertsPolicy.categoryEnabled(c, "monitor_recovered"));
        check("categories partial: missing key mining_reward stays on", WalletAlertsPolicy.categoryEnabled(c, "mining_reward"));
        check("categories partial: unknown key ignored (bogus still true)", WalletAlertsPolicy.categoryEnabled(c, "bogus"));
        check("categories partial: mining_mature default on", WalletAlertsPolicy.categoryEnabled(c, "mining_mature"));
        check("categories partial: deposit index matches KINDS", c.categories[WalletAlertsPolicy.kindIndex("deposit")] == false);
        check("categories partial: autostake_proposal default on", WalletAlertsPolicy.categoryEnabled(c, "autostake_proposal"));
    }

    static void testParseOutboxEventsValidation() {
        String longId = "id-";
        for (int i = 0; i < 200; i++) longId += "x";
        String longAmt = "12345678901234567890123456789012345678901234567890"; // 50 chars
        String[] events = {
                ev(1, "deposit:100:aaaaaaaaaaaaaaaa", "deposit", 1700000000L, "25"),   // valid
                ev(2, "   ", "deposit", 1700000000L, "25"),                             // blank id -> invalid
                ev(3, null, "deposit", 1700000000L, "25"),                              // null id -> invalid
                ev(4, "bad id", "deposit", 1700000000L, "25"),                          // space in id -> invalid
                ev(5, "bad\\tid", "deposit", 1700000000L, "25"),                         // JSON \t -> parsed tab in id -> invalid
                ev(6, longId, "deposit", 1700000000L, "25"),                            // over-long id -> invalid
                evRawSeq("\"7\"", "deposit:100:bbbb", "deposit", "1700000000", "\"25\""), // string seq -> invalid
                evRawSeq("0", "deposit:100:bbbb", "deposit", "1700000000", "\"25\""),    // seq 0 -> invalid
                evRawSeq("-1", "deposit:100:bbbb", "deposit", "1700000000", "\"25\""),   // negative seq -> invalid
                evRawSeq("1000000001", "deposit:100:bbbb", "deposit", "1700000000", "\"25\""), // > ACK_MAX_SEQ -> invalid
                evRawSeq("8", "deposit:100:bbbb", "deposit", "1700000000.5", "\"25\""),  // fractional at -> invalid
                evRawSeq("9", "deposit:100:bbbb", "deposit", "-5", "\"25\""),            // negative at -> invalid
                evRawSeq("10", " deposit:100:cccc ", "deposit", "1700000000", "\"25\""), // trimmed id -> valid
                "5",                                                                      // not an object -> invalid
                evRawSeq("11", "monitor_failed:2:no_snapshot", null, "1700000000", "null"), // null kind -> kept (unknown kind)
                evRawSeq("12", "deposit:100:dddd", "deposit", "1700000000", "25"),       // amount not a string -> null
                evRawSeq("13", "deposit:100:eeee", "deposit", "1700000000", "\"" + longAmt + "\""), // capped at 40
                evRawSeq("14", "deposit:100:ffff", "deposit", "1700000000", "\" 10\\n0\\t\"") // control chars stripped
        };
        WalletAlertsPolicy.Outbox out = WalletAlertsPolicy.parseOutbox(outbox(14, 0, true, ALL_ON, false, 1, events));
        check("events validation: parsed", out != null);
        eq("events validation: dropped invalid count", 12, out.droppedInvalid);
        eq("events validation: kept events", 6, out.events.size());
        eq("events validation: first kept seq", 1L, out.events.get(0).seq);
        eq("events validation: first kept id", "deposit:100:aaaaaaaaaaaaaaaa", out.events.get(0).id);
        eq("events validation: trimmed id kept", 10L, out.events.get(1).seq);
        eq("events validation: trimmed id value", "deposit:100:cccc", out.events.get(1).id);
        eq("events validation: null kind kept as empty kind", "", out.events.get(2).kind);
        check("events validation: unknown/blank kind is not a known kind", !WalletAlertsPolicy.isKnownKind(out.events.get(2).kind));
        eq("events validation: non-string amount becomes null", null, out.events.get(3).amountZ0);
        eq("events validation: over-long amount capped to 40 chars", 40, out.events.get(4).amountZ0.length());
        check("events validation: kept amount is the first 40 digits", out.events.get(4).amountZ0.startsWith("1234567890"));
        eq("events validation: control chars stripped in kept amount", "100", out.events.get(5).amountZ0);
        WalletAlertsPolicy.Outbox out2 = WalletAlertsPolicy.parseOutbox(outbox(14, 0, true, ALL_ON, false, 1,
                evRawSeq("13", "deposit:100:eeee", "deposit", "1700000000", "\" 10\\n0\\t\"")));
        eq("events validation: control chars stripped and trimmed", "100", out2.events.get(0).amountZ0);
        WalletAlertsPolicy.Outbox out3 = WalletAlertsPolicy.parseOutbox(outbox(14, 0, true, ALL_ON, false, 1,
                evRawSeq("13", "deposit:100:eeee", "deposit", "1700000000", "\"  \"")));
        eq("events validation: blank amount becomes null", null, out3.events.get(0).amountZ0);

        // Top-level non-integral seq falls back to 0 rather than rejecting the whole reply.
        WalletAlertsPolicy.Outbox badSeq = WalletAlertsPolicy.parseOutbox("{\"ok\":true,\"seq\":\"x\",\"acked_seq\":-3,\"trimmed_below\":1.5,\"more\":\"yes\",\"notifications\":1,\"permission\":\"weird\",\"events\":[]}");
        check("events validation: bad top-level seq still parsed", badSeq != null);
        eq("events validation: bad top-level seq defaults 0", 0L, badSeq.seq);
        eq("events validation: negative acked_seq defaults 0", 0L, badSeq.ackedSeq);
        eq("events validation: fractional trimmed_below defaults 0", 0L, badSeq.trimmedBelow);
        check("events validation: non-boolean more is false", !badSeq.more);
        check("events validation: non-boolean notifications is false", !badSeq.notifications);
        eq("events validation: unrecognised permission is unknown", "unknown", badSeq.permission);
        eq("events validation: non-list events gives empty list", 0, WalletAlertsPolicy.parseOutbox("{\"ok\":true,\"events\":{}}").events.size());
        eq("events validation: null events gives empty list", 0, WalletAlertsPolicy.parseOutbox("{\"ok\":true,\"events\":null}").events.size());

        // Events beyond OUTBOX_MAX_EVENTS (64) are not read and more is forced true so the
        // cursor stops at the last processed event instead of jumping past the unread entries.
        String[] many = new String[70];
        for (int i = 0; i < many.length; i++) many[i] = ev(i + 1, "deposit:1:ev" + i, "deposit", 1700000000L + i, "1");
        WalletAlertsPolicy.Outbox capped = WalletAlertsPolicy.parseOutbox(outbox(70, 0, true, ALL_ON, false, 1, many));
        eq("events validation: list capped at 64 events", 64, capped.events.size());
        check("events validation: over-long list forces more", capped.more);
        eq("events validation: last kept seq is 64", 64L, capped.events.get(63).seq);
    }

    // ------------------------------------------------------------------ deliver

    static void testDeliverBasics() {
        String json = outbox(3, 0, true, ALL_ON, false, 1,
                ev(1, "deposit:100:aaaa", "deposit", 1700000100L, "25"),
                ev(2, "mining_reward:101:bbbb", "mining_reward", 1700000101L, "0.5"),
                ev(3, "monitor_failed:1:disconnected", "monitor_failed", 1700000102L, null));
        WalletAlertsPolicy.Outbox out = WalletAlertsPolicy.parseOutbox(json);
        WalletAlertsPolicy.DeliveredSet ds = new WalletAlertsPolicy.DeliveredSet();
        WalletAlertsPolicy.Progress p = prog(0, 0);
        FakePoster poster = new FakePoster();
        WalletAlertsPolicy.PollResult r = WalletAlertsPolicy.deliver(out, ds, p, true, false, poster);
        eq("deliver basics: posted", 3, r.posted);
        eq("deliver basics: poster posted", 3, poster.posted());
        eq("deliver basics: poster called", 3, poster.calls);
        eq("deliver basics: first posted id", "deposit:100:aaaa", poster.postedIds.get(0));
        eq("deliver basics: second posted kind", "mining_reward", poster.postedKinds.get(1));
        eq("deliver basics: second posted amount", "0.5", poster.postedAmounts.get(1));
        eq("deliver basics: third posted amount empty (Alert normalises null)", "", poster.postedAmounts.get(2));
        eq("deliver basics: first posted at", 1700000100L, poster.postedAts.get(0).longValue());
        eq("deliver basics: unlocked flag false", Boolean.FALSE, poster.lockedFlags.get(0));
        eq("deliver basics: permission flag true", Boolean.TRUE, poster.permFlags.get(0));
        eq("deliver basics: delivered seqs size", 3, r.deliveredSeqs.size());
        eq("deliver basics: delivered seq 1", 1L, r.deliveredSeqs.get(0).longValue());
        eq("deliver basics: delivered seq 3", 3L, r.deliveredSeqs.get(2).longValue());
        eq("deliver basics: progress lastSeq", 3L, p.lastSeq);
        eq("deliver basics: progress ackedSeq", 3L, p.ackedSeq);
        eq("deliver basics: result nextSeq", 3L, r.nextSeq);
        eq("deliver basics: result ackedSeq", 3L, r.ackedSeq);
        check("deliver basics: needAck true", r.needAck);
        eq("deliver basics: delivered set size", 3, ds.size());
        check("deliver basics: delivered contains id1", ds.contains("deposit:100:aaaa"));
        check("deliver basics: delivered contains id2", ds.contains("mining_reward:101:bbbb"));
        check("deliver basics: delivered contains id3", ds.contains("monitor_failed:1:disconnected"));
        eq("deliver basics: skippedDuplicate 0", 0, r.skippedDuplicate);
        eq("deliver basics: skippedDisabled 0", 0, r.skippedDisabled);
        eq("deliver basics: skippedUnknown 0", 0, r.skippedUnknown);
        eq("deliver basics: skippedInvalid 0", 0, r.skippedInvalid);

        // Re-playing the same page with the advanced cursor does nothing at all.
        WalletAlertsPolicy.PollResult r2 = WalletAlertsPolicy.deliver(out, ds, p, true, false, poster);
        eq("deliver replay: no new posts", 0, r2.posted);
        eq("deliver replay: poster not called again", 3, poster.calls);
        eq("deliver replay: no delivered seqs", 0, r2.deliveredSeqs.size());
        eq("deliver replay: progress unchanged", 3L, p.lastSeq);
        eq("deliver replay: acked unchanged", 3L, p.ackedSeq);
        check("deliver replay: needAck false", !r2.needAck);
        eq("deliver replay: skippedDuplicate 0 (seq <= lastSeq is skipped before kind checks)", 0, r2.skippedDuplicate);
        eq("deliver replay: delivered set still 3", 3, ds.size());
    }

    static void testDeliverAfterCursorAndMore() {
        // Page 1 of 2: more=true stops the cursor at the last processed event, not at out.seq.
        String page1 = outbox(14, 5, true, ALL_ON, true, 1,
                ev(6, "deposit:200:a1", "deposit", 1700000200L, "1"),
                ev(7, "deposit:201:a2", "deposit", 1700000201L, "2"),
                ev(8, "deposit:202:a3", "deposit", 1700000202L, "3"));
        WalletAlertsPolicy.Outbox o1 = WalletAlertsPolicy.parseOutbox(page1);
        WalletAlertsPolicy.DeliveredSet ds = new WalletAlertsPolicy.DeliveredSet();
        WalletAlertsPolicy.Progress p = prog(5, 5);
        FakePoster poster = new FakePoster();
        WalletAlertsPolicy.PollResult r1 = WalletAlertsPolicy.deliver(o1, ds, p, true, false, poster);
        eq("more page1: posted 3", 3, r1.posted);
        eq("more page1: cursor stops at last processed seq", 8L, p.lastSeq);
        eq("more page1: result nextSeq", 8L, r1.nextSeq);
        eq("more page1: ackedSeq follows the posted seqs", 8L, p.ackedSeq);
        eq("more page1: result ackedSeq", 8L, r1.ackedSeq);
        check("more page1: needAck true", r1.needAck);
        eq("more page1: delivered seqs", "[6, 7, 8]", r1.deliveredSeqs.toString());

        // Page 2: more=false jumps the cursor to out.seq (events 11..14 are not deliverable and
        // the top-level seq is the server's current cursor).
        String page2 = outbox(14, 5, true, ALL_ON, false, 1,
                ev(9, "deposit:203:a4", "deposit", 1700000203L, "4"),
                ev(10, "deposit:204:a5", "deposit", 1700000204L, "5"));
        WalletAlertsPolicy.Outbox o2 = WalletAlertsPolicy.parseOutbox(page2);
        WalletAlertsPolicy.PollResult r2 = WalletAlertsPolicy.deliver(o2, ds, p, true, false, poster);
        eq("more page2: posted 2", 2, r2.posted);
        eq("more page2: cursor jumps to out.seq", 14L, p.lastSeq);
        eq("more page2: result nextSeq", 14L, r2.nextSeq);
        eq("more page2: ackedSeq jumps to out.seq", 14L, p.ackedSeq);
        check("more page2: needAck true", r2.needAck);
        eq("more page2: delivered seqs", "[9, 10]", r2.deliveredSeqs.toString());
        eq("more page2: poster posted total", 5, poster.posted());

        // Empty page with an advanced server cursor: cursor + ack cursor jump, nothing to ack.
        String empty = outbox(20, 14, true, ALL_ON, false, 1);
        WalletAlertsPolicy.Outbox o3 = WalletAlertsPolicy.parseOutbox(empty);
        WalletAlertsPolicy.PollResult r3 = WalletAlertsPolicy.deliver(o3, ds, p, true, false, poster);
        eq("empty page: posted 0", 0, r3.posted);
        eq("empty page: cursor jumps to server seq", 20L, p.lastSeq);
        eq("empty page: ackedSeq jumps to server seq", 20L, p.ackedSeq);
        check("empty page: needAck false (nothing delivered, cursor already acked)", !r3.needAck);
        eq("empty page: delivered seqs empty", 0, r3.deliveredSeqs.size());

        // Events at or below the cursor are ignored even when the server re-serves them.
        String old = outbox(22, 20, true, ALL_ON, false, 1,
                ev(19, "deposit:old1", "deposit", 1700000000L, "1"),
                ev(20, "deposit:old2", "deposit", 1700000001L, "1"),
                ev(21, "deposit:205:a6", "deposit", 1700000205L, "6"));
        WalletAlertsPolicy.Outbox o4 = WalletAlertsPolicy.parseOutbox(old);
        WalletAlertsPolicy.PollResult r4 = WalletAlertsPolicy.deliver(o4, ds, p, true, false, poster);
        eq("old page: only the new event is posted", 1, r4.posted);
        eq("old page: posted id", "deposit:205:a6", poster.postedIds.get(poster.postedIds.size() - 1));
        eq("old page: delivered seqs", "[21]", r4.deliveredSeqs.toString());
        eq("old page: cursor at server seq", 22L, p.lastSeq);
        eq("old page: acked at server seq", 22L, p.ackedSeq);
        check("old page: needAck true", r4.needAck);
    }

    static void testDeliverTrimmedBelowAndSeqRegression() {
        // 1) Bounded retention (alerts.md sections 6.3/10): the cursor (40) is older than the
        // retained outbox window (trimmed_below 100 -> after < trimmed_below - 1). The backlog is
        // dropped, never replayed: the cursor and ack cursor jump to the server's issued seq (300)
        // and nothing is posted, even though the page still carries retained events 100/101 with
        // more=true. The ack body then reports the jump only (no delivered seqs).
        String trimmed = outbox(300, 40, true, ALL_ON, true, 100,
                ev(100, "deposit:900:t1", "deposit", 1700000900L, "25"),
                ev(101, "deposit:901:t2", "deposit", 1700000901L, "5"));
        WalletAlertsPolicy.Outbox ot = WalletAlertsPolicy.parseOutbox(trimmed);
        WalletAlertsPolicy.DeliveredSet dst = new WalletAlertsPolicy.DeliveredSet();
        WalletAlertsPolicy.Progress pt = prog(40, 40);
        FakePoster postert = new FakePoster();
        WalletAlertsPolicy.PollResult rt = WalletAlertsPolicy.deliver(ot, dst, pt, true, false, postert);
        eq("trimmed: backlog not posted", 0, rt.posted);
        eq("trimmed: poster never called", 0, postert.calls);
        eq("trimmed: skippedDisabled/Unknown stay 0", 0, rt.skippedDisabled + rt.skippedUnknown);
        eq("trimmed: cursor jumps to server seq", 300L, pt.lastSeq);
        eq("trimmed: ack cursor jumps to server seq", 300L, pt.ackedSeq);
        eq("trimmed: result nextSeq", 300L, rt.nextSeq);
        eq("trimmed: result ackedSeq", 300L, rt.ackedSeq);
        eq("trimmed: delivered seqs empty", 0, rt.deliveredSeqs.size());
        check("trimmed: nothing recorded as delivered", dst.size() == 0);
        // NodeService acks when progress.lastSeq > the persisted acked cursor (40) and reports
        // the jumped cursor with no delivered seqs, so the server's pending count drains.
        eq("trimmed: ack body reports the jump only", "{\"acked_seq\":300,\"delivered\":[],\"permission\":\"granted\",\"system_blocked\":false,\"duplicates\":0}",
                WalletAlertsPolicy.ackBody(pt.lastSeq, rt.deliveredSeqs, "granted", false, rt.skippedDuplicate));

        // Boundary: after == trimmed_below - 1 (99) missed nothing -> the retained events are
        // delivered normally and the cursor reaches the server seq.
        String boundary = outbox(102, 99, true, ALL_ON, false, 100,
                ev(100, "deposit:910:b1", "deposit", 1700000910L, "1"),
                ev(101, "deposit:911:b2", "deposit", 1700000911L, "2"),
                ev(102, "deposit:912:b3", "deposit", 1700000912L, "3"));
        WalletAlertsPolicy.Progress pb = prog(99, 99);
        FakePoster posterb = new FakePoster();
        WalletAlertsPolicy.PollResult rb = WalletAlertsPolicy.deliver(WalletAlertsPolicy.parseOutbox(boundary), new WalletAlertsPolicy.DeliveredSet(), pb, true, false, posterb);
        eq("trimmed boundary: retained events delivered", 3, rb.posted);
        eq("trimmed boundary: cursor reaches server seq", 102L, pb.lastSeq);
        eq("trimmed boundary: acked reaches server seq", 102L, pb.ackedSeq);
        check("trimmed boundary: needAck true", rb.needAck);

        // A cursor one below the boundary but with an empty retained outbox (trimmed_below is
        // seq+1) is not a gap: nothing exists to deliver and the cursor simply follows out.seq.
        String emptyTrimmed = outbox(300, 40, true, ALL_ON, false, 301);
        WalletAlertsPolicy.Progress pe = prog(40, 40);
        WalletAlertsPolicy.PollResult re = WalletAlertsPolicy.deliver(WalletAlertsPolicy.parseOutbox(emptyTrimmed), new WalletAlertsPolicy.DeliveredSet(), pe, true, false, new FakePoster());
        eq("trimmed empty outbox: zero posts", 0, re.posted);
        eq("trimmed empty outbox: cursor at server seq", 300L, pe.lastSeq);
        eq("trimmed empty outbox: acked at server seq", 300L, pe.ackedSeq);

        // 2) Server sequence regression: run/alerts.json was reset after corruption, so the
        // server issues seq 1.. again while the phone cursor is still 42. The cursor rewinds to
        // the server's own ack cursor (0) and the new events are posted once.
        String reset = outbox(2, 0, true, ALL_ON, false, 1,
                ev(1, "deposit:501:n1", "deposit", 1700001000L, "3"),
                ev(2, "deposit:502:n2", "deposit", 1700001001L, "4"));
        WalletAlertsPolicy.Outbox ores = WalletAlertsPolicy.parseOutbox(reset);
        WalletAlertsPolicy.DeliveredSet dres = new WalletAlertsPolicy.DeliveredSet();
        dres.add("deposit:499:old");
        WalletAlertsPolicy.Progress pres = prog(42, 42);
        FakePoster posterR = new FakePoster();
        WalletAlertsPolicy.PollResult rr = WalletAlertsPolicy.deliver(ores, dres, pres, true, false, posterR);
        eq("regression: new events posted after reset", 2, rr.posted);
        eq("regression: posted ids", "[deposit:501:n1, deposit:502:n2]", posterR.postedIds.toString());
        eq("regression: delivered seqs", "[1, 2]", rr.deliveredSeqs.toString());
        eq("regression: cursor rewound to new server seq", 2L, pres.lastSeq);
        eq("regression: ack cursor follows", 2L, pres.ackedSeq);
        eq("regression: result nextSeq", 2L, rr.nextSeq);
        check("regression: needAck true", rr.needAck);
        check("regression: older delivered id kept in the set", dres.size() == 3 && dres.contains("deposit:499:old"));

        // Regression with permission denied: the cursor rewinds and nothing is posted, but the
        // ack is still owed so the denied report and the new cursor reach the server.
        WalletAlertsPolicy.Progress pden = prog(42, 42);
        FakePoster posterD = new FakePoster();
        WalletAlertsPolicy.PollResult rd = WalletAlertsPolicy.deliver(ores, new WalletAlertsPolicy.DeliveredSet(), pden, false, false, posterD);
        eq("regression denied: zero posts", 0, rd.posted);
        eq("regression denied: cursor rewound", 2L, pden.lastSeq);
        eq("regression denied: acked rewound", 2L, pden.ackedSeq);
        check("regression denied: ack owed", rd.needAck);

        // Regression using the server's own ack cursor: if the reset state already acked seq 1,
        // the rewind starts after it (seq 2 only).
        String resetAcked = outbox(2, 1, true, ALL_ON, false, 1,
                ev(1, "deposit:501:n1", "deposit", 1700001000L, "3"),
                ev(2, "deposit:502:n2", "deposit", 1700001001L, "4"));
        WalletAlertsPolicy.Progress pra = prog(42, 42);
        FakePoster posterA = new FakePoster();
        WalletAlertsPolicy.PollResult ra = WalletAlertsPolicy.deliver(WalletAlertsPolicy.parseOutbox(resetAcked), new WalletAlertsPolicy.DeliveredSet(), pra, true, false, posterA);
        eq("regression server ack: only seq above the server ack is posted", 1, ra.posted);
        eq("regression server ack: posted seq 2 id", "deposit:502:n2", posterA.postedIds.get(0));
        eq("regression server ack: delivered seqs [2]", "[2]", ra.deliveredSeqs.toString());
        eq("regression server ack: cursor at server seq", 2L, pra.lastSeq);
        check("regression server ack: needAck true", ra.needAck);

        // Regression to an empty server (seq 0): the cursor rewinds to 0 and nothing is owed.
        String empty = outbox(0, 0, true, ALL_ON, false, 1);
        WalletAlertsPolicy.Progress pz = prog(42, 42);
        WalletAlertsPolicy.PollResult rz = WalletAlertsPolicy.deliver(WalletAlertsPolicy.parseOutbox(empty), new WalletAlertsPolicy.DeliveredSet(), pz, true, false, new FakePoster());
        eq("regression empty: zero posts", 0, rz.posted);
        eq("regression empty: cursor rewinds to 0", 0L, pz.lastSeq);
        eq("regression empty: acked rewinds to 0", 0L, pz.ackedSeq);
        check("regression empty: no ack owed", !rz.needAck);
    }

    static void testDeliverSkipsDisabledCategories() {
        String cats = "{\"deposit\":false}";
        String json = outbox(4, 0, true, cats, false, 1,
                ev(1, "deposit:100:d1", "deposit", 1700000000L, "5"),
                ev(2, "mining_reward:101:m1", "mining_reward", 1700000001L, "1"),
                ev(3, "deposit:102:d2", "deposit", 1700000002L, "5"),
                ev(4, "monitor_recovered:1", "monitor_recovered", 1700000003L, null));
        WalletAlertsPolicy.Outbox out = WalletAlertsPolicy.parseOutbox(json);
        WalletAlertsPolicy.DeliveredSet ds = new WalletAlertsPolicy.DeliveredSet();
        WalletAlertsPolicy.Progress p = prog(0, 0);
        FakePoster poster = new FakePoster();
        WalletAlertsPolicy.PollResult r = WalletAlertsPolicy.deliver(out, ds, p, true, false, poster);
        eq("disabled: posted only enabled categories", 2, r.posted);
        eq("disabled: skippedDisabled", 2, r.skippedDisabled);
        eq("disabled: poster ids", "[mining_reward:101:m1, monitor_recovered:1]", poster.postedIds.toString());
        eq("disabled: delivered seqs", "[2, 4]", r.deliveredSeqs.toString());
        eq("disabled: cursor jumps to out.seq", 4L, p.lastSeq);
        eq("disabled: ackedSeq jumps (nothing pending)", 4L, p.ackedSeq);
        check("disabled: needAck true", r.needAck);
        check("disabled: disabled ids were never delivered", !ds.contains("deposit:100:d1") && !ds.contains("deposit:102:d2"));
        eq("disabled: delivered set size", 2, ds.size());

        // Re-enabling the category never retro-delivers the skipped events: a (hypothetical)
        // re-serve of seq 1/3 plus a new seq 5 posts only seq 5.
        String replay = outbox(5, 4, true, ALL_ON, false, 1,
                ev(1, "deposit:100:d1", "deposit", 1700000000L, "5"),
                ev(3, "deposit:102:d2", "deposit", 1700000002L, "5"),
                ev(5, "deposit:103:d3", "deposit", 1700000004L, "7"));
        WalletAlertsPolicy.Outbox o2 = WalletAlertsPolicy.parseOutbox(replay);
        WalletAlertsPolicy.PollResult r2 = WalletAlertsPolicy.deliver(o2, ds, p, true, false, poster);
        eq("disabled re-enable: only the new deposit is posted", 1, r2.posted);
        eq("disabled re-enable: posted id", "deposit:103:d3", poster.postedIds.get(poster.postedIds.size() - 1));
        eq("disabled re-enable: old disabled events not posted", 3, poster.posted());

        // With more=true, disabled events interleaved with an enabled one stop the cursor at
        // the last processed event (the next page continues from there).
        String cats3 = "{\"deposit\":false}";
        String moreJson = outbox(10, 0, true, cats3, true, 1,
                ev(1, "deposit:1:x1", "deposit", 1700000000L, "1"),
                ev(2, "deposit:2:x2", "deposit", 1700000001L, "1"),
                ev(3, "mining_reward:3:x3", "mining_reward", 1700000002L, "2"));
        WalletAlertsPolicy.Outbox om = WalletAlertsPolicy.parseOutbox(moreJson);
        WalletAlertsPolicy.Progress pm = prog(0, 0);
        FakePoster poster2 = new FakePoster();
        WalletAlertsPolicy.PollResult rm = WalletAlertsPolicy.deliver(om, new WalletAlertsPolicy.DeliveredSet(), pm, true, false, poster2);
        eq("disabled+more: posted 1", 1, rm.posted);
        eq("disabled+more: skippedDisabled 2", 2, rm.skippedDisabled);
        eq("disabled+more: cursor stops at last processed event", 3L, pm.lastSeq);
        eq("disabled+more: ackedSeq 3", 3L, pm.ackedSeq);
        check("disabled+more: needAck true", rm.needAck);
    }

    static void testDeliverDedupeById() {
        WalletAlertsPolicy.DeliveredSet ds = new WalletAlertsPolicy.DeliveredSet();
        ds.add("deposit:100:dup");
        String json = outbox(2, 0, true, ALL_ON, false, 1,
                ev(1, "deposit:100:dup", "deposit", 1700000000L, "25"),
                ev(2, "mining_reward:101:new", "mining_reward", 1700000001L, "0.5"));
        WalletAlertsPolicy.Outbox out = WalletAlertsPolicy.parseOutbox(json);
        WalletAlertsPolicy.Progress p = prog(0, 0);
        FakePoster poster = new FakePoster();
        WalletAlertsPolicy.PollResult r = WalletAlertsPolicy.deliver(out, ds, p, true, false, poster);
        eq("dedupe by id: duplicate never posted", 1, r.posted);
        eq("dedupe by id: skippedDuplicate 1", 1, r.skippedDuplicate);
        eq("dedupe by id: poster called once", 1, poster.calls);
        eq("dedupe by id: posted id", "mining_reward:101:new", poster.postedIds.get(0));
        eq("dedupe by id: delivered seqs", "[2]", r.deliveredSeqs.toString());
        eq("dedupe by id: cursor 2", 2L, p.lastSeq);
        eq("dedupe by id: acked 2", 2L, p.ackedSeq);
        check("dedupe by id: needAck true", r.needAck);
        eq("dedupe by id: delivered set size 2", 2, ds.size());

        // Restart with a LOST cursor (after=0) but the persisted delivered-id set: every event
        // of the re-served page is already delivered -> zero posts, zero duplicates posted.
        WalletAlertsPolicy.DeliveredSet persisted = WalletAlertsPolicy.DeliveredSet.parse(ds.serialize());
        WalletAlertsPolicy.Progress p0 = prog(0, 0);
        FakePoster poster2 = new FakePoster();
        WalletAlertsPolicy.PollResult r2 = WalletAlertsPolicy.deliver(out, persisted, p0, true, false, poster2);
        eq("restart lost cursor: zero posts", 0, r2.posted);
        eq("restart lost cursor: poster never called", 0, poster2.calls);
        eq("restart lost cursor: both counted as duplicates", 2, r2.skippedDuplicate);
        eq("restart lost cursor: no delivered seqs", 0, r2.deliveredSeqs.size());
        eq("restart lost cursor: cursor catches up to out.seq", 2L, p0.lastSeq);
        eq("restart lost cursor: acked catches up", 2L, p0.ackedSeq);
        check("restart lost cursor: needAck false (nothing delivered, cursor acked)", !r2.needAck);
        eq("restart lost cursor: delivered set unchanged", 2, persisted.size());
    }

    static void testDeliverUnknownKind() {
        String json = outbox(3, 0, true, ALL_ON, false, 1,
                ev(1, "future_kind:9:zz", "future_kind", 1700000000L, "1"),
                ev(2, "deposit:100:ok", "deposit", 1700000001L, "2"),
                ev(3, "", "deposit", 1700000002L, "3")); // blank id is dropped by the parser
        WalletAlertsPolicy.Outbox out = WalletAlertsPolicy.parseOutbox(json);
        eq("unknown kind: parser dropped blank-id event", 1, out.droppedInvalid);
        WalletAlertsPolicy.Progress p = prog(0, 0);
        FakePoster poster = new FakePoster();
        WalletAlertsPolicy.PollResult r = WalletAlertsPolicy.deliver(out, new WalletAlertsPolicy.DeliveredSet(), p, true, false, poster);
        eq("unknown kind: skippedUnknown 1", 1, r.skippedUnknown);
        eq("unknown kind: skippedInvalid carries parser drops", 1, r.skippedInvalid);
        eq("unknown kind: posted 1", 1, r.posted);
        eq("unknown kind: poster id", "deposit:100:ok", poster.postedIds.get(0));
        eq("unknown kind: delivered seqs [2]", "[2]", r.deliveredSeqs.toString());
        eq("unknown kind: cursor 3", 3L, p.lastSeq);
        eq("unknown kind: acked 3", 3L, p.ackedSeq);
        check("unknown kind: needAck true", r.needAck);
    }

    static void testDeliverPermissionDenied() {
        String json = outbox(2, 0, true, ALL_ON, false, 1,
                ev(1, "deposit:100:p1", "deposit", 1700000000L, "25"),
                ev(2, "deposit:101:p2", "deposit", 1700000001L, "5"));
        WalletAlertsPolicy.Outbox out = WalletAlertsPolicy.parseOutbox(json);
        WalletAlertsPolicy.DeliveredSet ds = new WalletAlertsPolicy.DeliveredSet();
        WalletAlertsPolicy.Progress p = prog(0, 0);
        FakePoster poster = new FakePoster();
        WalletAlertsPolicy.PollResult r = WalletAlertsPolicy.deliver(out, ds, p, false, false, poster);
        eq("denied: zero posts", 0, r.posted);
        eq("denied: poster never called", 0, poster.calls);
        eq("denied: no delivered seqs", 0, r.deliveredSeqs.size());
        eq("denied: delivered set stays empty (no retro-post on a later grant)", 0, ds.size());
        eq("denied: cursor advances", 2L, p.lastSeq);
        eq("denied: ack cursor advances", 2L, p.ackedSeq);
        eq("denied: result nextSeq", 2L, r.nextSeq);
        eq("denied: result ackedSeq", 2L, r.ackedSeq);
        check("denied: needAck false (nothing to acknowledge)", !r.needAck);
        eq("denied: ack body reports denied + blocked", "{\"acked_seq\":2,\"delivered\":[],\"permission\":\"denied\",\"system_blocked\":true,\"duplicates\":0}",
                WalletAlertsPolicy.ackBody(p.lastSeq, r.deliveredSeqs, "denied", true, r.skippedDuplicate));

        // Later permission grant: the denied events are NOT retro-posted; only new seq 3 posts.
        String laterJson = outbox(3, 2, true, ALL_ON, false, 1,
                ev(1, "deposit:100:p1", "deposit", 1700000000L, "25"),
                ev(2, "deposit:101:p2", "deposit", 1700000001L, "5"),
                ev(3, "deposit:102:p3", "deposit", 1700000002L, "7"));
        WalletAlertsPolicy.Outbox later = WalletAlertsPolicy.parseOutbox(laterJson);
        FakePoster poster2 = new FakePoster();
        WalletAlertsPolicy.PollResult r2 = WalletAlertsPolicy.deliver(later, ds, p, true, false, poster2);
        eq("denied then granted: only the new event is posted", 1, r2.posted);
        eq("denied then granted: poster called once", 1, poster2.calls);
        eq("denied then granted: posted id", "deposit:102:p3", poster2.postedIds.get(0));
        eq("denied then granted: delivered seqs [3]", "[3]", r2.deliveredSeqs.toString());
        check("denied then granted: needAck true", r2.needAck);
        eq("denied then granted: ack cursor 3", 3L, r2.ackedSeq);

        // Master switch off: the outbox returns events:[] and the unchanged seq; the cursor
        // jumps to seq so events from before the switch-off are never delivered late.
        String offJson = outbox(7, 3, false, ALL_ON, false, 1);
        WalletAlertsPolicy.Outbox off = WalletAlertsPolicy.parseOutbox(offJson);
        WalletAlertsPolicy.Progress pOff = prog(0, 0);
        FakePoster poster3 = new FakePoster();
        WalletAlertsPolicy.PollResult r3 = WalletAlertsPolicy.deliver(off, new WalletAlertsPolicy.DeliveredSet(), pOff, true, false, poster3);
        check("master off: notifications false parsed", !off.notifications);
        eq("master off: zero posts", 0, r3.posted);
        eq("master off: poster never called", 0, poster3.calls);
        eq("master off: cursor jumps to seq", 7L, pOff.lastSeq);
        eq("master off: acked cursor jumps too", 7L, pOff.ackedSeq);
        check("master off: needAck false", !r3.needAck);
    }

    static void testDeliverPosterFailure() {
        String json = outbox(3, 0, true, ALL_ON, false, 1,
                ev(1, "deposit:100:f1", "deposit", 1700000000L, "1"),
                ev(2, "deposit:101:f2", "deposit", 1700000001L, "2"),
                ev(3, "deposit:102:f3", "deposit", 1700000002L, "3"));
        WalletAlertsPolicy.Outbox out = WalletAlertsPolicy.parseOutbox(json);
        WalletAlertsPolicy.DeliveredSet ds = new WalletAlertsPolicy.DeliveredSet();
        WalletAlertsPolicy.Progress p = prog(0, 0);
        FakePoster poster = new FakePoster();
        poster.failOnCall = 2;
        WalletAlertsPolicy.PollResult r = WalletAlertsPolicy.deliver(out, ds, p, true, false, poster);
        eq("poster failure: two posted", 2, r.posted);
        eq("poster failure: poster attempted all three", 3, poster.calls);
        eq("poster failure: failed id not in delivered set", 2, ds.size());
        check("poster failure: failed id not recorded", !ds.contains("deposit:101:f2"));
        check("poster failure: first and third recorded", ds.contains("deposit:100:f1") && ds.contains("deposit:102:f3"));
        eq("poster failure: delivered seqs skip the failed one", "[1, 3]", r.deliveredSeqs.toString());
        eq("poster failure: cursor still advances", 3L, p.lastSeq);
        eq("poster failure: ack cursor at highest delivered", 3L, p.ackedSeq);
        check("poster failure: needAck true (delivered seqs pending)", r.needAck);

        // Sole event fails: not delivered, cursor advances, ack cursor does not, needAck asks
        // for the cursor to be acknowledged.
        String one = outbox(1, 0, true, ALL_ON, false, 1, ev(1, "deposit:100:only", "deposit", 1700000000L, "9"));
        WalletAlertsPolicy.Outbox o2 = WalletAlertsPolicy.parseOutbox(one);
        WalletAlertsPolicy.DeliveredSet ds2 = new WalletAlertsPolicy.DeliveredSet();
        WalletAlertsPolicy.Progress p2 = prog(0, 0);
        FakePoster poster2 = new FakePoster();
        poster2.failOnCall = 1;
        WalletAlertsPolicy.PollResult r2 = WalletAlertsPolicy.deliver(o2, ds2, p2, true, false, poster2);
        eq("poster failure sole: zero posted", 0, r2.posted);
        eq("poster failure sole: delivered set empty", 0, ds2.size());
        eq("poster failure sole: cursor advances", 1L, p2.lastSeq);
        eq("poster failure sole: ack cursor does not advance", 0L, p2.ackedSeq);
        eq("poster failure sole: result ackedSeq 0", 0L, r2.ackedSeq);
        check("poster failure sole: needAck true (cursor moved past acked)", r2.needAck);
        eq("poster failure sole: delivered seqs empty", 0, r2.deliveredSeqs.size());
    }

    static void testDeliverLockedAndContent() {
        String json = outbox(2, 0, true, ALL_ON, false, 1,
                ev(1, "deposit:100:l1", "deposit", 1700000000L, "25"),
                ev(2, "autostake_proposal:intent:7", "autostake_proposal", 1700000001L, "100"));
        WalletAlertsPolicy.Outbox out = WalletAlertsPolicy.parseOutbox(json);
        FakePoster lockedPoster = new FakePoster();
        WalletAlertsPolicy.PollResult rl = WalletAlertsPolicy.deliver(out, new WalletAlertsPolicy.DeliveredSet(), prog(0, 0), true, true, lockedPoster);
        eq("locked deliver: posted 2", 2, rl.posted);
        eq("locked deliver: poster sees screenLocked true", Boolean.TRUE, lockedPoster.lockedFlags.get(0));
        eq("locked deliver: poster sees screenLocked true (2)", Boolean.TRUE, lockedPoster.lockedFlags.get(1));
        eq("locked deliver: poster sees permissionGranted true", Boolean.TRUE, lockedPoster.permFlags.get(0));
        FakePoster openPoster = new FakePoster();
        WalletAlertsPolicy.PollResult ro = WalletAlertsPolicy.deliver(out, new WalletAlertsPolicy.DeliveredSet(), prog(0, 0), true, false, openPoster);
        eq("unlocked deliver: posted 2", 2, ro.posted);
        eq("unlocked deliver: poster sees screenLocked false", Boolean.FALSE, openPoster.lockedFlags.get(0));
        eq("unlocked deliver: poster sees screenLocked false (2)", Boolean.FALSE, openPoster.lockedFlags.get(1));

        for (int i = 0; i < WalletAlertsPolicy.KINDS.length; i++) {
            String kind = WalletAlertsPolicy.KINDS[i];
            WalletAlertsPolicy.Alert a = new WalletAlertsPolicy.Alert("evt-" + i, kind, 1700000000L, "25");
            WalletAlertsPolicy.Content locked = WalletAlertsPolicy.build(a, true, true);
            WalletAlertsPolicy.Content pub = WalletAlertsPolicy.publicVersion(a);
            WalletAlertsPolicy.Content open = WalletAlertsPolicy.build(a, false, true);
            check("content " + kind + ": locked is generic", locked != null && locked.sensitiveHidden
                    && WalletAlertsPolicy.TITLE_LOCKED.equals(locked.title)
                    && !WalletAlertsPolicy.containsSensitive(locked.title + " " + locked.body, a));
            check("content " + kind + ": public version is the generic locked content", pub != null && pub.sensitiveHidden
                    && pub.title.equals(locked.title) && pub.body.equals(locked.body)
                    && !WalletAlertsPolicy.containsSensitive(pub.title + " " + pub.body, a));
            check("content " + kind + ": public version body has no digits besides Z0", !pub.body.replace("Z0", "").matches(".*[0-9].*"));
            check("content " + kind + ": unlocked detail has label and amount", open != null && !open.sensitiveHidden
                    && open.title.equals(WalletAlertsPolicy.TITLE_UNLOCKED)
                    && open.body.contains(WalletAlertsPolicy.kindLabel(kind)) && open.body.contains("25"));
            check("content " + kind + ": notification id unchanged", open.notificationId == 23000 + i && locked.notificationId == 23000 + i);
        }
        eq("content: publicVersion(null) is null", null, WalletAlertsPolicy.publicVersion(null));
        eq("content: publicVersion(unknown kind) is null", null, WalletAlertsPolicy.publicVersion(new WalletAlertsPolicy.Alert("x", "bogus", 1L, "25")));
    }

    static void testDeliverNullSafety() {
        WalletAlertsPolicy.PollResult r = WalletAlertsPolicy.deliver(null, null, null, true, false, null);
        check("null safety: deliver(null) returns zeros", r != null && r.posted == 0 && r.nextSeq == 0 && r.ackedSeq == 0 && !r.needAck);
        WalletAlertsPolicy.Progress p = prog(4, 3);
        WalletAlertsPolicy.PollResult r2 = WalletAlertsPolicy.deliver(null, new WalletAlertsPolicy.DeliveredSet(), p, true, false, null);
        check("null safety: deliver(null outbox) keeps progress", r2.posted == 0 && p.lastSeq == 4 && p.ackedSeq == 3 && r2.nextSeq == 4 && r2.ackedSeq == 3);
        WalletAlertsPolicy.Outbox empty = WalletAlertsPolicy.parseOutbox("{\"ok\":true,\"seq\":6,\"events\":[{\"seq\":6,\"id\":\"deposit:1:q\",\"kind\":\"deposit\",\"at\":1,\"amount_z0\":\"2\"}]}");
        WalletAlertsPolicy.PollResult r3 = WalletAlertsPolicy.deliver(empty, new WalletAlertsPolicy.DeliveredSet(), prog(5, 5), true, false, null);
        eq("null safety: null poster counts as not delivered", 0, r3.posted);
        check("null safety: null poster advances cursor and asks for the cursor ack", r3.nextSeq == 6 && r3.needAck);
    }

    // ------------------------------------------------------------------ DeliveredSet

    static void testDeliveredSet() {
        WalletAlertsPolicy.DeliveredSet empty = WalletAlertsPolicy.DeliveredSet.parse(null);
        eq("delivered set: parse(null) empty", 0, empty.size());
        eq("delivered set: serialize empty", "", empty.serialize());
        eq("delivered set: parse(\"\") empty", 0, WalletAlertsPolicy.DeliveredSet.parse("").size());
        check("delivered set: contains(null) false", !empty.contains(null));
        check("delivered set: contains(\"\") false", !empty.contains(""));
        check("delivered set: add(null) false", !empty.add(null));
        check("delivered set: add(\"\") false", !empty.add(""));
        check("delivered set: add(\"  \") false", !empty.add("  "));
        eq("delivered set: still empty", 0, empty.size());

        WalletAlertsPolicy.DeliveredSet parsed = WalletAlertsPolicy.DeliveredSet.parse("\n  a  \n b \n a \n\n b\r\nc\n");
        eq("delivered set: parse trims blanks and duplicates", 3, parsed.size());
        check("delivered set: parse keeps a", parsed.contains("a"));
        check("delivered set: parse keeps b", parsed.contains("b"));
        check("delivered set: parse keeps c (CRLF line)", parsed.contains("c"));
        eq("delivered set: serialize round trip", "a\nb\nc", parsed.serialize());
        WalletAlertsPolicy.DeliveredSet again = WalletAlertsPolicy.DeliveredSet.parse(parsed.serialize());
        check("delivered set: parse(serialize) stable", again.size() == 3 && again.contains("a") && again.contains("c"));
        WalletAlertsPolicy.DeliveredSet bad = WalletAlertsPolicy.DeliveredSet.parse("ok:1\nbad id\nbad\tid\n\n");
        eq("delivered set: malformed stored ids are dropped", 1, bad.size());
        check("delivered set: valid stored id kept", bad.contains("ok:1"));

        WalletAlertsPolicy.DeliveredSet addSet = new WalletAlertsPolicy.DeliveredSet();
        check("delivered set: add new returns true", addSet.add("x:1"));
        check("delivered set: add duplicate returns false", !addSet.add("x:1"));
        eq("delivered set: size after dup add", 1, addSet.size());
        check("delivered set: add with surrounding spaces normalised", addSet.add("  y:2 ") && addSet.contains("y:2"));
        eq("delivered set: size 2", 2, addSet.size());

        WalletAlertsPolicy.DeliveredSet capped = new WalletAlertsPolicy.DeliveredSet();
        for (int i = 0; i < 300; i++) capped.add("id" + i);
        eq("delivered set: cap 256", 256, capped.size());
        check("delivered set: oldest beyond cap trimmed (id0 gone)", !capped.contains("id0"));
        check("delivered set: id43 gone", !capped.contains("id43"));
        check("delivered set: id44 oldest retained", capped.contains("id44"));
        check("delivered set: newest retained (id299)", capped.contains("id299"));
        String ser = capped.serialize();
        String[] lines = ser.split("\n");
        eq("delivered set: serialized lines 256", 256, lines.length);
        eq("delivered set: oldest first in serialization", "id44", lines[0]);
        eq("delivered set: newest last in serialization", "id299", lines[255]);
        WalletAlertsPolicy.DeliveredSet reparsed = WalletAlertsPolicy.DeliveredSet.parse(ser);
        eq("delivered set: reparsed size 256", 256, reparsed.size());
        check("delivered set: reparsed keeps oldest and newest", reparsed.contains("id44") && reparsed.contains("id299"));
        StringBuilder stored = new StringBuilder();
        for (int i = 0; i < 300; i++) {
            if (i > 0) stored.append('\n');
            stored.append("s").append(i);
        }
        WalletAlertsPolicy.DeliveredSet over = WalletAlertsPolicy.DeliveredSet.parse(stored.toString());
        eq("delivered set: parse caps stored list at 256", 256, over.size());
        check("delivered set: parse keeps the newest stored ids", over.contains("s299") && over.contains("s44") && !over.contains("s43"));
        capped.clear();
        eq("delivered set: clear empties", 0, capped.size());
    }

    // ------------------------------------------------------------------ ackBody / outboxPath

    static void testAckBody() {
        eq("ack body: granted", "{\"acked_seq\":14,\"delivered\":[13,14],\"permission\":\"granted\",\"system_blocked\":false,\"duplicates\":0}",
                WalletAlertsPolicy.ackBody(14, Arrays.asList(Long.valueOf(13), Long.valueOf(14)), "granted", false, 0));
        eq("ack body: denied + blocked", "{\"acked_seq\":2,\"delivered\":[],\"permission\":\"denied\",\"system_blocked\":true,\"duplicates\":3}",
                WalletAlertsPolicy.ackBody(2, new ArrayList<Long>(), "denied", true, 3));
        eq("ack body: duplicates only", "{\"acked_seq\":0,\"delivered\":[],\"permission\":\"granted\",\"system_blocked\":false,\"duplicates\":5}",
                WalletAlertsPolicy.ackBody(0, null, "granted", false, 5));
        check("ack body: permission GRANTED normalised", WalletAlertsPolicy.ackBody(0, null, "GRANTED", false, 0).contains("\"permission\":\"granted\""));
        check("ack body: permission unknown kept", WalletAlertsPolicy.ackBody(0, null, "unknown", false, 0).contains("\"permission\":\"unknown\""));
        check("ack body: null permission fails closed to denied", WalletAlertsPolicy.ackBody(0, null, null, false, 0).contains("\"permission\":\"denied\""));
        check("ack body: empty permission fails closed to denied", WalletAlertsPolicy.ackBody(0, null, "", false, 0).contains("\"permission\":\"denied\""));
        check("ack body: weird permission fails closed to denied", WalletAlertsPolicy.ackBody(0, null, "maybe", false, 0).contains("\"permission\":\"denied\""));
        eq("ack body: duplicate and invalid seqs removed", "{\"acked_seq\":9,\"delivered\":[3,2],\"permission\":\"denied\",\"system_blocked\":true,\"duplicates\":1}",
                WalletAlertsPolicy.ackBody(9, Arrays.asList(Long.valueOf(3), Long.valueOf(3), Long.valueOf(2), Long.valueOf(0), Long.valueOf(-1), Long.valueOf(1000000001L), null, Long.valueOf(2)), "denied", true, 1));
        check("ack body: negative acked_seq clamps to 0", WalletAlertsPolicy.ackBody(-5, null, "granted", false, 0).startsWith("{\"acked_seq\":0,"));
        check("ack body: too large acked_seq clamps to ACK_MAX_SEQ", WalletAlertsPolicy.ackBody(5000000000L, null, "granted", false, 0).startsWith("{\"acked_seq\":1000000000,"));
        check("ack body: negative duplicates clamps to 0", WalletAlertsPolicy.ackBody(0, null, "granted", false, -2).endsWith("\"duplicates\":0}"));
        check("ack body: too large duplicates clamps to 1000", WalletAlertsPolicy.ackBody(0, null, "granted", false, 9999).endsWith("\"duplicates\":1000}"));
        ArrayList<Long> many = new ArrayList<Long>();
        for (long i = 1; i <= 200; i++) many.add(Long.valueOf(i));
        String capped = WalletAlertsPolicy.ackBody(200, many, "granted", false, 0);
        String arr = capped.substring(capped.indexOf('[') + 1, capped.indexOf(']'));
        eq("ack body: delivered capped at 128 entries", 128, arr.split(",").length);
        check("ack body: capped delivered list starts at 1 and ends at 128", arr.startsWith("1,2,3,") && arr.endsWith(",127,128"));
        String body = WalletAlertsPolicy.ackBody(42, Arrays.asList(Long.valueOf(41), Long.valueOf(42)), "granted", false, 2);
        check("ack body: only integers and enum strings (charset)", body.matches("[0-9a-z_{}\":,\\[\\]]+"));
        check("ack body: has no amount-like or id-like secret", !body.contains("25") && !body.contains("deposit") && !body.contains("z0dash") && !body.contains("intent"));
        List<String> keys = new ArrayList<String>();
        Object parsed = NodeRpcJson.parse(body);
        check("ack body: parses as a JSON object", parsed instanceof Map);
        Map<?, ?> m = (Map<?, ?>) parsed;
        for (Object k : m.keySet()) keys.add(String.valueOf(k));
        eq("ack body: exactly the five documented keys", "[acked_seq, delivered, permission, system_blocked, duplicates]", keys.toString());
        eq("ack body: acked_seq value", 42L, ((Number) m.get("acked_seq")).longValue());
        eq("ack body: delivered array size", 2, ((List<?>) m.get("delivered")).size());
        eq("ack body: delivered[0]", 41L, ((Number) ((List<?>) m.get("delivered")).get(0)).longValue());
        eq("ack body: permission value", "granted", m.get("permission"));
        eq("ack body: system_blocked value", Boolean.FALSE, m.get("system_blocked"));
        eq("ack body: duplicates value", 2L, ((Number) m.get("duplicates")).longValue());
    }

    static void testOutboxPath() {
        eq("outbox path: default", "/api/alerts/outbox?after=0&limit=16", WalletAlertsPolicy.outboxPath(0, 16));
        eq("outbox path: cursor", "/api/alerts/outbox?after=42&limit=16", WalletAlertsPolicy.outboxPath(42, WalletAlertsPolicy.OUTBOX_DEFAULT_LIMIT));
        eq("outbox path: limit clamped to 64", "/api/alerts/outbox?after=5&limit=64", WalletAlertsPolicy.outboxPath(5, 200));
        eq("outbox path: limit min 1", "/api/alerts/outbox?after=0&limit=1", WalletAlertsPolicy.outboxPath(-5, 0));
        eq("outbox path: negative cursor clamps to 0", "/api/alerts/outbox?after=0&limit=16", WalletAlertsPolicy.outboxPath(-1, 16));
        eq("outbox path: default limit constant", 16, WalletAlertsPolicy.OUTBOX_DEFAULT_LIMIT);
        eq("outbox path: max events constant", 64, WalletAlertsPolicy.OUTBOX_MAX_EVENTS);
        eq("outbox path: ack max seq constant", 1000000000L, WalletAlertsPolicy.ACK_MAX_SEQ);
        eq("outbox path: ack max delivered constant", 128, WalletAlertsPolicy.ACK_MAX_DELIVERED);
        eq("outbox path: ack max duplicates constant", 1000, WalletAlertsPolicy.ACK_MAX_DUPLICATES);
        eq("outbox path: delivered ids cap constant", 256, WalletAlertsPolicy.DELIVERED_IDS_MAX);
        eq("outbox path: amount cap constant", 40, WalletAlertsPolicy.AMOUNT_MAX_CHARS);
    }

    // ------------------------------------------------------------------ restart simulation

    static void testSimulatedRestart() {
        // Poll 1: cursor 4, server issues seq 5 (deposit) and 6 (bond_confirmed).
        String first = outbox(6, 4, true, ALL_ON, false, 1,
                ev(5, "deposit:300:r1", "deposit", 1700000300L, "10"),
                ev(6, "bond_confirmed:intent:3", "bond_confirmed", 1700000301L, "100"));
        WalletAlertsPolicy.Outbox o1 = WalletAlertsPolicy.parseOutbox(first);
        WalletAlertsPolicy.DeliveredSet ds = new WalletAlertsPolicy.DeliveredSet();
        WalletAlertsPolicy.Progress p = prog(4, 4);
        FakePoster poster = new FakePoster();
        WalletAlertsPolicy.PollResult r1 = WalletAlertsPolicy.deliver(o1, ds, p, true, false, poster);
        eq("restart: poll1 posted 2", 2, r1.posted);
        eq("restart: poll1 delivered seqs", "[5, 6]", r1.deliveredSeqs.toString());
        check("restart: poll1 needAck", r1.needAck);
        // NodeService persists before acking: cursor, delivered ids, queued delivered seqs.
        String persistedCursor = String.valueOf(p.lastSeq);
        String persistedDelivered = ds.serialize();
        String persistedUnacked = r1.deliveredSeqs.toString().replaceAll("[\\[\\] ]", ""); // "5,6"
        String ack1 = WalletAlertsPolicy.ackBody(p.lastSeq, r1.deliveredSeqs, "granted", false, r1.skippedDuplicate);
        eq("restart: poll1 ack body", "{\"acked_seq\":6,\"delivered\":[5,6],\"permission\":\"granted\",\"system_blocked\":false,\"duplicates\":0}", ack1);
        // Ack succeeded: the service clears the queued seqs and records the confirmed ack cursor.
        String confirmedAckCursor = String.valueOf(p.lastSeq);
        eq("restart: persisted values", "6|deposit:300:r1\nbond_confirmed:intent:3|5,6|6", persistedCursor + "|" + persistedDelivered + "|" + persistedUnacked + "|" + confirmedAckCursor);

        // Service + app restart: new objects from the persisted strings, the server re-serves
        // the same page (a lost response / replay): nothing is posted again.
        WalletAlertsPolicy.DeliveredSet ds2 = WalletAlertsPolicy.DeliveredSet.parse(persistedDelivered);
        WalletAlertsPolicy.Progress p2 = prog(Long.parseLong(persistedCursor), Long.parseLong(confirmedAckCursor));
        FakePoster poster2 = new FakePoster();
        WalletAlertsPolicy.PollResult r2 = WalletAlertsPolicy.deliver(o1, ds2, p2, true, false, poster2);
        eq("restart: replayed page posts nothing", 0, r2.posted);
        eq("restart: poster never called", 0, poster2.calls);
        eq("restart: cursor unchanged", 6L, p2.lastSeq);
        check("restart: no ack owed", !r2.needAck);
        check("restart: delivered set survived", ds2.size() == 2 && ds2.contains("deposit:300:r1") && ds2.contains("bond_confirmed:intent:3"));

        // New event while the service was dead: delivered exactly once after the restart.
        String second = outbox(7, 6, true, ALL_ON, false, 1, ev(7, "autostake_proposal:intent:8", "autostake_proposal", 1700000302L, "100"));
        WalletAlertsPolicy.Outbox o2 = WalletAlertsPolicy.parseOutbox(second);
        WalletAlertsPolicy.PollResult r3 = WalletAlertsPolicy.deliver(o2, ds2, p2, true, false, poster2);
        eq("restart: new event posted once", 1, r3.posted);
        eq("restart: new event id", "autostake_proposal:intent:8", poster2.postedIds.get(0));
        eq("restart: delivered seqs [7]", "[7]", r3.deliveredSeqs.toString());
        eq("restart: cursor 7", 7L, p2.lastSeq);
        eq("restart: acked 7", 7L, p2.ackedSeq);
        check("restart: needAck true", r3.needAck);
        String ack2 = WalletAlertsPolicy.ackBody(p2.lastSeq, r3.deliveredSeqs, "granted", false, r3.skippedDuplicate);
        eq("restart: ack body 2", "{\"acked_seq\":7,\"delivered\":[7],\"permission\":\"granted\",\"system_blocked\":false,\"duplicates\":0}", ack2);
        // Another replay of the second page: still nothing.
        FakePoster poster3 = new FakePoster();
        WalletAlertsPolicy.PollResult r4 = WalletAlertsPolicy.deliver(o2, ds2, p2, true, false, poster3);
        eq("restart: second replay posts nothing", 0, r4.posted);
        eq("restart: second replay poster never called", 0, poster3.calls);

        // A duplicate suppression count reported in the ack reaches the server body.
        String dupAck = WalletAlertsPolicy.ackBody(7, null, "granted", false, 4);
        check("restart: skipped duplicates reported in ack", dupAck.contains("\"duplicates\":4"));
    }

    public static void main(String[] args) {
        testParseOutboxValid();
        testParseOutboxMalformed();
        testParseOutboxCategoriesDefaults();
        testParseOutboxEventsValidation();
        testDeliverBasics();
        testDeliverAfterCursorAndMore();
        testDeliverTrimmedBelowAndSeqRegression();
        testDeliverSkipsDisabledCategories();
        testDeliverDedupeById();
        testDeliverUnknownKind();
        testDeliverPermissionDenied();
        testDeliverPosterFailure();
        testDeliverLockedAndContent();
        testDeliverNullSafety();
        testDeliveredSet();
        testAckBody();
        testOutboxPath();
        testSimulatedRestart();
        System.out.println("WalletAlertsDelivery tests: " + pass + " passed, " + fail + " failed");
        if (fail != 0) System.exit(1);
    }
}
