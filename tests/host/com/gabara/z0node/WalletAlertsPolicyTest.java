package com.gabara.z0node;

import java.util.HashSet;
import java.util.Set;

/**
 * Host tests for WalletAlertsPolicy (pure Java, no Android needed): channel/kind constants,
 * labels, locked-screen redaction, unlocked detail, dedupe of replayed event ids, lifecycle
 * markers that are not alerts, denied-permission history preservation and null/unknown safety.
 * Run with tests/host/run_java_tests.sh.
 */
public class WalletAlertsPolicyTest {
    static int pass = 0, fail = 0;

    static final String[] KINDS = {
            "deposit", "mining_mature", "staking_mature", "bond_confirmed", "bond_failed", "monitor_failed",
            "mining_reward", "staking_reward", "autostake_proposal", "monitor_recovered"
    };
    static final String[] LABELS = {
            "New deposit", "Mining reward matured", "Staking reward matured",
            "Bond created", "Automatic bond failed", "Balance monitoring interrupted",
            "Mining reward received", "Staking reward received",
            "Automatic staking proposal ready", "Balance monitoring restored"
    };
    /** Synthetic placeholders only (never a real address or txid). */
    static final String ADDR = "z01fixtureaddress";
    static final String ADDR_TEST = "z0t1fixtureaddress";
    static final String ADDR_DEV = "z0dev1fixtureaddress";
    static final String TXID16 = "0123456789abcdef";
    static final String TXID32 = "0123456789abcdef0123456789abcdef";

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

    static WalletAlertsPolicy.Alert alert(String id, String kind, long at, String amount) {
        return new WalletAlertsPolicy.Alert(id, kind, at, amount);
    }

    static void testConstants() {
        eq("constants: channel id", "z0-wallet-alerts", WalletAlertsPolicy.CHANNEL_ID);
        eq("constants: channel name", "Wallet alerts", WalletAlertsPolicy.CHANNEL_NAME);
        eq("constants: notification id base", 23000, WalletAlertsPolicy.NOTIF_ID_BASE);
        eq("constants: ten alert kinds", 10, WalletAlertsPolicy.KINDS.length);
        eq("constants: alert route hash", "#/settings/alerts", WalletAlertsPolicy.ALERT_ROUTE);
        for (int i = 0; i < KINDS.length; i++) {
            eq("constants: kind " + i + " is " + KINDS[i], KINDS[i], WalletAlertsPolicy.KINDS[i]);
            eq("constants: kindIndex(" + KINDS[i] + ")", i, WalletAlertsPolicy.kindIndex(KINDS[i]));
            check("constants: isKnownKind(" + KINDS[i] + ")", WalletAlertsPolicy.isKnownKind(KINDS[i]));
            eq("constants: notificationId(" + KINDS[i] + ")", 23000 + i, WalletAlertsPolicy.notificationId(KINDS[i]));
        }
        Set<String> kindSet = new HashSet<String>();
        Set<Integer> idSet = new HashSet<Integer>();
        for (String k : WalletAlertsPolicy.KINDS) {
            kindSet.add(k);
            idSet.add(WalletAlertsPolicy.notificationId(k));
        }
        eq("constants: kinds are unique", 10, kindSet.size());
        eq("constants: notification ids are unique and stable", 10, idSet.size());
        check("constants: notification ids are NOTIF_ID_BASE + index",
                WalletAlertsPolicy.notificationId("deposit") == 23000
                        && WalletAlertsPolicy.notificationId("deposit") == 23000
                        && WalletAlertsPolicy.notificationId("monitor_failed") == 23005);
        check("constants: legacy notification ids 23000..23005 never moved",
                WalletAlertsPolicy.notificationId("mining_mature") == 23001
                        && WalletAlertsPolicy.notificationId("staking_mature") == 23002
                        && WalletAlertsPolicy.notificationId("bond_confirmed") == 23003
                        && WalletAlertsPolicy.notificationId("bond_failed") == 23004);
        check("constants: new Phase 2 notification ids are 23006..23009",
                WalletAlertsPolicy.notificationId("mining_reward") == 23006
                        && WalletAlertsPolicy.notificationId("staking_reward") == 23007
                        && WalletAlertsPolicy.notificationId("autostake_proposal") == 23008
                        && WalletAlertsPolicy.notificationId("monitor_recovered") == 23009);
        eq("constants: notificationId(unknown)", -1, WalletAlertsPolicy.notificationId("bogus"));
        eq("constants: notificationId(null)", -1, WalletAlertsPolicy.notificationId(null));
        eq("constants: kindIndex(unknown)", -1, WalletAlertsPolicy.kindIndex("bogus"));
        eq("constants: kindIndex(null)", -1, WalletAlertsPolicy.kindIndex(null));
        check("constants: restart is not an alert kind", !WalletAlertsPolicy.isKnownKind("restart"));
        check("constants: replay_same_events is not an alert kind", !WalletAlertsPolicy.isKnownKind("replay_same_events"));
        check("constants: empty kind is not known", !WalletAlertsPolicy.isKnownKind(""));
        check("constants: null kind is not known", !WalletAlertsPolicy.isKnownKind(null));
        check("constants: kinds are case-sensitive", !WalletAlertsPolicy.isKnownKind("DEPOSIT"));
    }

    static void testLabels() {
        for (int i = 0; i < KINDS.length; i++) {
            eq("label: " + KINDS[i], LABELS[i], WalletAlertsPolicy.kindLabel(KINDS[i]));
        }
        eq("label: unknown kind has no label", "", WalletAlertsPolicy.kindLabel("bogus"));
        eq("label: null kind has no label", "", WalletAlertsPolicy.kindLabel(null));
        eq("label: empty kind has no label", "", WalletAlertsPolicy.kindLabel(""));
        eq("label: wrong case has no label", "", WalletAlertsPolicy.kindLabel("Deposit"));
    }

    static void testPublicText() {
        eq("public: locked title", "Z0 wallet activity", WalletAlertsPolicy.publicTitle(true));
        eq("public: unlocked title", "Gabara Z0", WalletAlertsPolicy.publicTitle(false));
        WalletAlertsPolicy.Alert withAmount = alert("evt-1", "deposit", 1000L, "25");
        Set<String> lockedBodies = new HashSet<String>();
        for (String k : KINDS) {
            String lockedTitle = WalletAlertsPolicy.publicTitle(true);
            String lockedBody = WalletAlertsPolicy.publicBody(k, true);
            String unlockedBody = WalletAlertsPolicy.publicBody(k, false);
            check("public: locked body for " + k + " is not empty", lockedBody != null && !lockedBody.isEmpty());
            check("public: locked body for " + k + " tells the owner to unlock", lockedBody.contains("Unlock"));
            check("public: locked body for " + k + " carries no amount", !lockedBody.contains("25"));
            check("public: locked body for " + k + " carries no address", !lockedBody.contains(ADDR) && !lockedBody.contains("z01"));
            check("public: locked body for " + k + " carries no txid", !lockedBody.contains(TXID16) && !lockedBody.contains(TXID32));
            check("public: locked body for " + k + " carries no @", lockedBody.indexOf('@') < 0);
            check("public: locked title+body for " + k + " passes containsSensitive", !WalletAlertsPolicy.containsSensitive(lockedTitle + " " + lockedBody, withAmount));
            check("public: locked body for " + k + " has no event id", !lockedBody.contains("evt-1"));
            eq("public: locked body for " + k + " is stable", lockedBody, WalletAlertsPolicy.publicBody(k, true));
            lockedBodies.add(lockedBody);
            check("public: unlocked body for " + k + " names the kind",
                    unlockedBody != null && unlockedBody.contains(WalletAlertsPolicy.kindLabel(k)));
            check("public: unlocked body for " + k + " has no literal null", unlockedBody != null && !unlockedBody.contains("null"));
            // Generic public text carries no digits at all besides the fixed "Z0" token.
            check("public: locked title for " + k + " has no digits besides Z0", !lockedTitle.replace("Z0", "").matches(".*[0-9].*"));
            check("public: locked body for " + k + " has no digits besides Z0", !lockedBody.replace("Z0", "").matches(".*[0-9].*"));
            check("public: kind label for " + k + " has no digits", !WalletAlertsPolicy.kindLabel(k).matches(".*[0-9].*"));
        }
        eq("public: each kind has its own locked sentence", 10, lockedBodies.size());
        String generic = WalletAlertsPolicy.publicBody(null, true);
        eq("public: null kind locked body is generic", WalletAlertsPolicy.LOCKED_GENERIC_BODY, generic);
        check("public: generic locked body carries no sensitive token", !WalletAlertsPolicy.containsSensitive(generic, withAmount));
        eq("public: unknown kind locked body is generic", WalletAlertsPolicy.LOCKED_GENERIC_BODY, WalletAlertsPolicy.publicBody("bogus", true));
        check("public: null kind unlocked body is safe", WalletAlertsPolicy.publicBody(null, false) != null
                && !WalletAlertsPolicy.publicBody(null, false).isEmpty()
                && !WalletAlertsPolicy.publicBody(null, false).contains("null"));
    }

    static void testContainsSensitive() {
        WalletAlertsPolicy.Alert a25 = alert("evt-1", "deposit", 1000L, "25");
        WalletAlertsPolicy.Alert a0 = alert("evt-1", "deposit", 1000L, "0");
        WalletAlertsPolicy.Alert aFrac = alert("evt-1", "deposit", 1000L, "0.5");
        WalletAlertsPolicy.Alert a25Frac = alert("evt-1", "deposit", 1000L, "25.5");
        WalletAlertsPolicy.Alert a1000 = alert("evt-1", "deposit", 1000L, "1000");
        WalletAlertsPolicy.Alert aNone = alert("evt-1", "deposit", 1000L, null);

        check("sensitive: null text", !WalletAlertsPolicy.containsSensitive(null, a25));
        check("sensitive: empty text", !WalletAlertsPolicy.containsSensitive("", a25));
        check("sensitive: plain locked title is clean", !WalletAlertsPolicy.containsSensitive("Z0 wallet activity", a25));
        check("sensitive: generic locked sentence is clean", !WalletAlertsPolicy.containsSensitive("New activity recorded. Unlock Gabara Z0 to view details.", a25));
        check("sensitive: amount 25 literal", WalletAlertsPolicy.containsSensitive("Deposit of 25 Z0", a25));
        check("sensitive: amount 25 bare", WalletAlertsPolicy.containsSensitive("25", a25));
        check("sensitive: amount 25 with trailing zeros", WalletAlertsPolicy.containsSensitive("Deposit of 25.00 Z0", a25));
        check("sensitive: amount 1000 with comma thousands in text", WalletAlertsPolicy.containsSensitive("1,000 Z0", a1000));
        check("sensitive: Z0 word does not match amount 1000", !WalletAlertsPolicy.containsSensitive("Z0 wallet activity", a1000));
        check("sensitive: zero amount is not sensitive", !WalletAlertsPolicy.containsSensitive("0 Z0", a0));
        check("sensitive: zero amount 0.0 is not sensitive", !WalletAlertsPolicy.containsSensitive("0.0 Z0", a0));
        check("sensitive: fractional amount 0.5 literal", WalletAlertsPolicy.containsSensitive("New deposit: 0.5 Z0", aFrac));
        check("sensitive: fractional amount 0.5 does not match Z0", !WalletAlertsPolicy.containsSensitive("Z0 wallet activity", aFrac));
        check("sensitive: fractional amount 25.5 literal", WalletAlertsPolicy.containsSensitive("Credit 25.5 Z0", a25Frac));
        check("sensitive: fractional amount 25.5 leaks via integer part", WalletAlertsPolicy.containsSensitive("Credit 25 Z0", a25Frac));
        check("sensitive: Z0 word does not match fractional amount", !WalletAlertsPolicy.containsSensitive("Z0 wallet activity", a25Frac));
        check("sensitive: null amount ignores numbers", !WalletAlertsPolicy.containsSensitive("Deposit of 25 Z0", aNone));
        check("sensitive: @ is sensitive", WalletAlertsPolicy.containsSensitive("contact owner@example.invalid", a25));
        check("sensitive: @ is sensitive with null alert", WalletAlertsPolicy.containsSensitive("a@b", null));
        check("sensitive: mainnet-shaped address", WalletAlertsPolicy.containsSensitive("to " + ADDR + " now", a25));
        check("sensitive: synthetic z01testaddress token", WalletAlertsPolicy.containsSensitive("to z01testaddress0000 now", a25));
        check("sensitive: test-network-shaped address", WalletAlertsPolicy.containsSensitive("to " + ADDR_TEST + " now", a25));
        check("sensitive: dev-network-shaped address", WalletAlertsPolicy.containsSensitive("to " + ADDR_DEV + " now", a25));
        check("sensitive: address is sensitive with null alert", WalletAlertsPolicy.containsSensitive(ADDR, null));
        check("sensitive: 16-char hex txid", WalletAlertsPolicy.containsSensitive("tx " + TXID16, a25));
        check("sensitive: 32-char hex txid", WalletAlertsPolicy.containsSensitive("tx " + TXID32, a25));
        check("sensitive: uppercase hex txid", WalletAlertsPolicy.containsSensitive("tx " + TXID16.toUpperCase(java.util.Locale.ROOT), a25));
        check("sensitive: 0x-prefixed txid", WalletAlertsPolicy.containsSensitive("tx 0x" + TXID16, a25));
        check("sensitive: 15-char hex is below the txid threshold", !WalletAlertsPolicy.containsSensitive("0123456789abcde", a25));
        check("sensitive: numeric height-like token", WalletAlertsPolicy.containsSensitive("block 1234567", a25));
        check("sensitive: mixed id-like token", WalletAlertsPolicy.containsSensitive("event evt_dep_0001 seen", a25));
        check("sensitive: deposit label word alone is clean", !WalletAlertsPolicy.containsSensitive("New deposit", a25));
        check("sensitive: unlocked deposit detail is sensitive",
                WalletAlertsPolicy.containsSensitive("New deposit: 25 Z0. Tap to view details.", a25));
    }

    static void testBuildLockedAndUnlocked() {
        WalletAlertsPolicy.Alert a = alert("evt-dep-1", "deposit", 1700000000000L, "25");

        WalletAlertsPolicy.Content locked = WalletAlertsPolicy.build(a, true, true);
        check("build locked: content built", locked != null);
        eq("build locked: title", "Z0 wallet activity", locked.title);
        check("build locked: sensitiveHidden", locked.sensitiveHidden);
        check("build locked: delivered with permission", locked.delivered);
        check("build locked: not duplicate", !locked.duplicate);
        eq("build locked: channel id", "z0-wallet-alerts", locked.channelId);
        eq("build locked: event id kept for in-app routing", "evt-dep-1", locked.eventId);
        eq("build locked: notification id", 23000, locked.notificationId);
        check("build locked: title+body pass containsSensitive", !WalletAlertsPolicy.containsSensitive(locked.title + " " + locked.body, a));
        check("build locked: body hides the amount", !locked.body.contains("25"));
        check("build locked: body hides the address", !locked.body.contains(ADDR) && !locked.body.contains("z01"));
        check("build locked: body hides the txid", !locked.body.contains(TXID16) && !locked.body.contains(TXID32));
        check("build locked: body hides the event id", !locked.title.contains("evt-dep-1") && !locked.body.contains("evt-dep-1"));
        check("build locked: body has no @", locked.body.indexOf('@') < 0);

        WalletAlertsPolicy.Content open = WalletAlertsPolicy.build(a, false, true);
        check("build unlocked: content built", open != null);
        eq("build unlocked: title", "Gabara Z0", open.title);
        check("build unlocked: sensitiveHidden is false", !open.sensitiveHidden);
        check("build unlocked: delivered with permission", open.delivered);
        check("build unlocked: not duplicate", !open.duplicate);
        eq("build unlocked: channel id", "z0-wallet-alerts", open.channelId);
        eq("build unlocked: notification id", 23000, open.notificationId);
        check("build unlocked: body has the kind label", open.body.contains("New deposit"));
        check("build unlocked: body has the synthetic amount", open.body.contains("25"));
        check("build unlocked: containsSensitive sees the amount", WalletAlertsPolicy.containsSensitive(open.body, a));
        check("build unlocked: no literal null", !open.body.contains("null") && !open.title.contains("null"));

        WalletAlertsPolicy.Content deniedUnlocked = WalletAlertsPolicy.build(a, false, false);
        check("build unlocked denied: delivered is false", !deniedUnlocked.delivered);
        check("build unlocked denied: content still built for in-app history", deniedUnlocked.body.contains("25") && !deniedUnlocked.sensitiveHidden);
        WalletAlertsPolicy.Content deniedLocked = WalletAlertsPolicy.build(a, true, false);
        check("build locked denied: delivered is false", !deniedLocked.delivered);
        check("build locked denied: still generic", deniedLocked.sensitiveHidden && deniedLocked.title.equals("Z0 wallet activity"));

        WalletAlertsPolicy.Alert markedLocked = new WalletAlertsPolicy.Alert("evt-2", "deposit", 1L, "25", true);
        WalletAlertsPolicy.Content failClosed = WalletAlertsPolicy.build(markedLocked, false, true);
        check("build: alert marked locked is hidden even when screen says unlocked", failClosed.sensitiveHidden
                && failClosed.title.equals("Z0 wallet activity")
                && !WalletAlertsPolicy.containsSensitive(failClosed.title + " " + failClosed.body, markedLocked));

        for (int i = 0; i < KINDS.length; i++) {
            WalletAlertsPolicy.Alert k = alert("evt-k-" + i, KINDS[i], 1000L + i, "25");
            WalletAlertsPolicy.Content lc = WalletAlertsPolicy.build(k, true, true);
            WalletAlertsPolicy.Content uc = WalletAlertsPolicy.build(k, false, true);
            check("build " + KINDS[i] + ": locked hides detail", lc != null && lc.sensitiveHidden
                    && lc.title.equals(WalletAlertsPolicy.TITLE_LOCKED)
                    && !WalletAlertsPolicy.containsSensitive(lc.title + " " + lc.body, k));
            check("build " + KINDS[i] + ": unlocked shows kind and amount", uc != null && !uc.sensitiveHidden
                    && uc.title.equals(WalletAlertsPolicy.TITLE_UNLOCKED)
                    && uc.body.contains(LABELS[i]) && uc.body.contains("25")
                    && WalletAlertsPolicy.containsSensitive(uc.body, k));
            eq("build " + KINDS[i] + ": notification id matches kind", 23000 + i, uc.notificationId);
            eq("build " + KINDS[i] + ": locked notification id matches unlocked", lc.notificationId, uc.notificationId);
        }

        WalletAlertsPolicy.Alert noAmount = alert("evt-noamt", "deposit", 1L, null);
        WalletAlertsPolicy.Content ucNoAmount = WalletAlertsPolicy.build(noAmount, false, true);
        check("build unlocked without amount: kind label shown and no null", ucNoAmount != null
                && ucNoAmount.body.contains("New deposit") && !ucNoAmount.body.contains("null"));
        WalletAlertsPolicy.Alert emptyAmount = alert("evt-eamt", "staking_mature", 1L, "");
        WalletAlertsPolicy.Content ucEmpty = WalletAlertsPolicy.build(emptyAmount, false, true);
        check("build unlocked empty amount: kind label shown", ucEmpty != null
                && ucEmpty.body.contains("Staking reward matured") && !ucEmpty.body.contains("null"));
        WalletAlertsPolicy.Alert rawNulls = alert("evt-rawnull", "deposit", 1L, "25");
        rawNulls.amountZ0 = null;
        WalletAlertsPolicy.Content ucRaw = WalletAlertsPolicy.build(rawNulls, false, true);
        check("build unlocked raw null amount: safe", ucRaw != null && !ucRaw.body.contains("null"));
    }

    static void testDedupeReplayAndLifecycle() {
        int n = KINDS.length;
        WalletAlertsPolicy.Log log = new WalletAlertsPolicy.Log();
        WalletAlertsPolicy.Alert[] first = new WalletAlertsPolicy.Alert[n];
        for (int i = 0; i < n; i++) {
            first[i] = alert("evt-" + i, KINDS[i], 1700000000000L + i, "25");
            WalletAlertsPolicy.Content c = log.dispatch(first[i], true, true);
            check("dedupe: first dispatch " + KINDS[i] + " delivered", c != null && c.delivered && !c.duplicate);
            check("dedupe: first dispatch " + KINDS[i] + " locked text is generic", c.sensitiveHidden
                    && !WalletAlertsPolicy.containsSensitive(c.title + " " + c.body, first[i]));
        }
        eq("dedupe: ten unique events", n, log.uniqueEventCount());
        eq("dedupe: no duplicates yet", 0, log.duplicateCount());
        eq("dedupe: ten system alerts", n, log.systemAlerts);
        eq("dedupe: ten history entries", n, log.history.size());
        check("dedupe: history preserved", log.historyPreserved());
        eq("dedupe: history keeps order (first id)", "evt-0", log.history.get(0).id);
        eq("dedupe: history keeps order (last id)", "evt-" + (n - 1), log.history.get(n - 1).id);

        log.recordLifecycle("restart");
        log.recordLifecycle("replay_same_events");
        log.recordLifecycle(null);
        log.recordLifecycle("something_unknown");
        eq("lifecycle: restart is not an alert (unique)", n, log.uniqueEventCount());
        eq("lifecycle: restart is not an alert (systemAlerts)", n, log.systemAlerts);
        eq("lifecycle: restart is not an alert (duplicates)", 0, log.duplicateCount());
        eq("lifecycle: restart is not an alert (history)", n, log.history.size());
        check("lifecycle: history still preserved", log.historyPreserved());

        for (int i = 0; i < n; i++) {
            WalletAlertsPolicy.Content d = log.dispatch(first[i], true, true);
            check("dedupe: replay " + KINDS[i] + " is a duplicate", d != null && d.duplicate && !d.delivered);
            check("dedupe: replay " + KINDS[i] + " text is still generic", d.sensitiveHidden
                    && !WalletAlertsPolicy.containsSensitive(d.title + " " + d.body, first[i]));
            eq("dedupe: replay " + KINDS[i] + " keeps the same notification id", 23000 + i, d.notificationId);
        }
        eq("dedupe: ten duplicates after one replay", n, log.duplicateCount());
        eq("dedupe: still ten unique events", n, log.uniqueEventCount());
        eq("dedupe: still ten system alerts after replay", n, log.systemAlerts);
        eq("dedupe: still ten history entries after replay", n, log.history.size());
        check("dedupe: history preserved after replay", log.historyPreserved());

        for (int i = 0; i < n; i++) log.dispatch(first[i], false, true);
        eq("dedupe: replay again counts duplicates", 2 * n, log.duplicateCount());
        eq("dedupe: replay again never re-alerts", n, log.systemAlerts);
        eq("dedupe: replay again never grows history", n, log.history.size());
        eq("dedupe: replay again keeps unique count", n, log.uniqueEventCount());

        WalletAlertsPolicy.Content lateDenied = log.dispatch(first[0], true, false);
        check("dedupe: replay with permission denied is still a duplicate", lateDenied != null && lateDenied.duplicate && !lateDenied.delivered);
        eq("dedupe: replay never changes systemAlerts", n, log.systemAlerts);
        eq("dedupe: duplicate count includes denied replay", 2 * n + 1, log.duplicateCount());

        WalletAlertsPolicy.Content unknown = log.dispatch(alert("evt-u", "restart", 1L, "25"), true, true);
        eq("dedupe: unknown kind dispatch returns null", null, unknown);
        eq("dedupe: unknown kind is ignored (unique)", n, log.uniqueEventCount());
        eq("dedupe: unknown kind is ignored (systemAlerts)", n, log.systemAlerts);
        eq("dedupe: unknown kind is ignored (duplicates)", 2 * n + 1, log.duplicateCount());
        eq("dedupe: null alert dispatch returns null", null, log.dispatch(null, true, true));
        eq("dedupe: null alert is ignored (unique)", n, log.uniqueEventCount());
    }

    static void testPermissionDenied() {
        WalletAlertsPolicy.Log log = new WalletAlertsPolicy.Log();
        WalletAlertsPolicy.Alert d1 = alert("evt-d1", "deposit", 1700000000000L, "25");
        WalletAlertsPolicy.Content c = log.dispatch(d1, false, false);
        check("denied: content still built", c != null);
        check("denied: delivered is false", !c.delivered);
        check("denied: not marked duplicate", !c.duplicate);
        eq("denied: zero system alerts", 0, log.systemAlerts);
        eq("denied: one in-app history entry", 1, log.history.size());
        eq("denied: one unique event", 1, log.uniqueEventCount());
        check("denied: history preserved", log.historyPreserved());
        eq("denied: history holds the event id", "evt-d1", log.history.get(0).id);
        check("denied: in-app history keeps the unlocked detail", c.body.contains("25") && !c.sensitiveHidden);

        log.permissionDenied("evt-d2", "mining_mature", 1700000001000L);
        eq("denied: permissionDenied keeps zero system alerts", 0, log.systemAlerts);
        eq("denied: permissionDenied adds an in-app history entry", 2, log.history.size());
        eq("denied: permissionDenied adds one unique event", 2, log.uniqueEventCount());
        check("denied: history preserved after permissionDenied", log.historyPreserved());
        boolean anyDelivered = false;
        for (WalletAlertsPolicy.Content stored : log.seen.values()) anyDelivered = anyDelivered || stored.delivered;
        check("denied: stored content is not delivered", !anyDelivered);

        log.permissionDenied("evt-d2", "mining_mature", 1700000001000L);
        eq("denied: repeated permissionDenied is deduplicated", 1, log.duplicateCount());
        eq("denied: repeated permissionDenied does not grow history", 2, log.history.size());
        eq("denied: repeated permissionDenied leaves systemAlerts at 0", 0, log.systemAlerts);
        log.permissionDenied("evt-d3", "bogus", 1L);
        log.permissionDenied(null, "bogus", 1L);
        log.permissionDenied(null, null, 1L);
        eq("denied: unknown kind in permissionDenied ignored", 2, log.uniqueEventCount());
        eq("denied: unknown kind in permissionDenied not counted as duplicate", 1, log.duplicateCount());

        WalletAlertsPolicy.Content later = log.dispatch(d1, true, true);
        check("denied: replay after permission granted does not alert late", later != null && later.duplicate && !later.delivered);
        eq("denied: systemAlerts still 0 after late replay", 0, log.systemAlerts);
        eq("denied: duplicates counted", 2, log.duplicateCount());
        eq("denied: history still 2", 2, log.history.size());

        WalletAlertsPolicy.Log granted = new WalletAlertsPolicy.Log();
        WalletAlertsPolicy.Content g = granted.dispatch(alert("evt-g1", "deposit", 1L, "25"), false, true);
        check("granted: delivered is true", g != null && g.delivered && !g.duplicate);
        eq("granted: one system alert", 1, granted.systemAlerts);
        eq("granted: one history entry", 1, granted.history.size());
        check("granted: history preserved", granted.historyPreserved());
    }

    static void testBlankIdFallback() {
        WalletAlertsPolicy.Log log = new WalletAlertsPolicy.Log();
        WalletAlertsPolicy.Alert a = alert(null, "deposit", 12345L, "25");
        WalletAlertsPolicy.Content c1 = log.dispatch(a, true, true);
        WalletAlertsPolicy.Content c2 = log.dispatch(a, true, true);
        check("blank id: identity-less event still built", c1 != null && !c1.duplicate);
        check("blank id: identical replay is deduplicated", c2 != null && c2.duplicate && !c2.delivered);
        eq("blank id: one unique event", 1, log.uniqueEventCount());
        eq("blank id: one duplicate", 1, log.duplicateCount());
        eq("blank id: one system alert", 1, log.systemAlerts);
        WalletAlertsPolicy.Alert other = alert(null, "deposit", 12346L, "25");
        log.dispatch(other, true, true);
        eq("blank id: different event fingerprint is a new event", 2, log.uniqueEventCount());
        eq("blank id: second event alerted", 2, log.systemAlerts);
    }

    static void testNullAndUnknownSafety() {
        eq("null: build null alert", null, WalletAlertsPolicy.build(null, true, true));
        eq("null: build unknown kind", null, WalletAlertsPolicy.build(alert("evt-x", "bogus", 1L, "25"), false, true));
        eq("null: build null kind", null, WalletAlertsPolicy.build(alert("evt-x", null, 1L, "25"), true, true));
        eq("null: build empty kind", null, WalletAlertsPolicy.build(alert("evt-x", "", 1L, "25"), true, true));
        WalletAlertsPolicy.Alert raw = new WalletAlertsPolicy.Alert("evt-raw", "deposit", 1L, "25");
        raw.kind = null;
        eq("null: raw null kind ignored", null, WalletAlertsPolicy.build(raw, false, false));
        eq("null: dispatch null-kind alert ignored", null, new WalletAlertsPolicy.Log().dispatch(raw, false, true));
        WalletAlertsPolicy.Alert rawId = new WalletAlertsPolicy.Alert(null, "deposit", 0L, null);
        eq("null: constructor normalises null id", "", rawId.id);
        eq("null: constructor normalises null amount", "", rawId.amountZ0);
        rawId.id = null;
        WalletAlertsPolicy.Content c = WalletAlertsPolicy.build(rawId, false, true);
        check("null: raw null id/amount builds safely", c != null && c.eventId.equals("") && !c.body.contains("null") && !c.title.contains("null"));
        WalletAlertsPolicy.Content h = WalletAlertsPolicy.build(rawId, true, true);
        check("null: raw null id/amount locked is generic", h != null && h.sensitiveHidden
                && h.title.equals("Z0 wallet activity") && !WalletAlertsPolicy.containsSensitive(h.title + " " + h.body, rawId));
        eq("null: log newLog works", 0, WalletAlertsPolicy.newLog().uniqueEventCount());
        check("null: empty log history is vacuously preserved", WalletAlertsPolicy.newLog().historyPreserved());
        WalletAlertsPolicy.Alert rawKind = new WalletAlertsPolicy.Alert("evt-rk", "bogus", 1L, "25");
        rawKind.kind = null;
        eq("null: log ignores null-kind alert", null, new WalletAlertsPolicy.Log().dispatch(rawKind, true, true));
    }

    public static void main(String[] args) {
        testConstants();
        testLabels();
        testPublicText();
        testContainsSensitive();
        testBuildLockedAndUnlocked();
        testDedupeReplayAndLifecycle();
        testPermissionDenied();
        testBlankIdFallback();
        testNullAndUnknownSafety();
        System.out.println("WalletAlertsPolicy tests: " + pass + " passed, " + fail + " failed");
        if (fail != 0) System.exit(1);
    }
}
