package com.gabara.z0node;

import android.Manifest;
import android.app.KeyguardManager;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.os.Build;

/**
 * Private-by-default Android notifications for optional Z0 wallet alerts (v3.2.0).
 *
 * This class only owns the Android plumbing: the "Wallet alerts" NotificationChannel (DEFAULT
 * importance, SECRET lock-screen visibility), the runtime permission / system-blocked / lock-state
 * probes and posting one notification. Every text and dedupe decision comes from
 * {@link WalletAlertsPolicy}, which is pure Java and host-tested.
 *
 * Locked-screen privacy: the channel is SECRET (VISIBILITY_SECRET), each notification is SECRET,
 * and every notification also carries a generic PUBLIC VERSION ({@code setPublicVersion}: fixed
 * title "Z0 wallet activity" + a kind-only sentence, built by
 * {@link WalletAlertsPolicy#publicVersion}) so any system surface that renders the public version
 * — or a user "hide sensitive content" lock-screen setting — never shows the detail. The policy
 * text itself is generic whenever the screen is locked at post time (no amounts, addresses, txids,
 * heights or ids); the unlocked detail (kind + display amount) is only used while the device is
 * unlocked.
 *
 * Tapping a notification opens {@link DashboardActivity} with {@code EXTRA_OPEN_ALERTS}, which
 * routes the dashboard to Settings -> Alerts without bypassing the app lock (the route is applied
 * only after the lock screen is dismissed when the dashboard lock is enabled).
 *
 * Denied POST_NOTIFICATIONS (Android 13+) or system-blocked notifications: permissionGranted()
 * / systemBlocked() report it, post() returns -1 and nothing is sent to the system; the events
 * stay in the dashboard's in-app history. post() never throws.
 */
final class WalletAlerts {
    private static final String CHANNEL_DESCRIPTION = "Private wallet alerts; details stay hidden on the lock screen";

    private WalletAlerts() {
    }

    /** Create (or refresh) the single "Wallet alerts" channel. Never throws. */
    static void ensureChannel(Context c) {
        if (c == null) return;
        try {
            if (Build.VERSION.SDK_INT < 26) return;
            NotificationManager nm = (NotificationManager) c.getSystemService(Context.NOTIFICATION_SERVICE);
            if (nm == null) return;
            NotificationChannel ch = new NotificationChannel(WalletAlertsPolicy.CHANNEL_ID, WalletAlertsPolicy.CHANNEL_NAME, NotificationManager.IMPORTANCE_DEFAULT);
            ch.setDescription(CHANNEL_DESCRIPTION);
            ch.setLockscreenVisibility(Notification.VISIBILITY_SECRET);
            nm.createNotificationChannel(ch);
        } catch (Throwable ignored) {
        }
    }

    /** True when the app may post notifications (always true below Android 13). */
    static boolean permissionGranted(Context c) {
        if (c == null) return false;
        if (Build.VERSION.SDK_INT < 33) return true;
        try {
            return c.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED;
        } catch (Throwable t) {
            return false;
        }
    }

    /**
     * True when Android blocks this app's notifications even though the runtime permission may be
     * granted: notifications disabled for the app (areNotificationsEnabled), or the
     * "Wallet alerts" channel was set to IMPORTANCE_NONE by the user. Fails closed: an unknown
     * NotificationManager state counts as blocked so the dashboard shows the real state and no
     * event is counted as a system alert.
     */
    static boolean systemBlocked(Context c) {
        if (c == null) return true;
        try {
            NotificationManager nm = (NotificationManager) c.getSystemService(Context.NOTIFICATION_SERVICE);
            if (nm == null) return true;
            if (!nm.areNotificationsEnabled()) return true;
            if (Build.VERSION.SDK_INT >= 26) {
                NotificationChannel ch = nm.getNotificationChannel(WalletAlertsPolicy.CHANNEL_ID);
                if (ch != null && ch.getImportance() == NotificationManager.IMPORTANCE_NONE) return true;
            }
            return false;
        } catch (Throwable t) {
            return true;
        }
    }

    /** True only when a notification posted now would really be shown: permission granted and not blocked. */
    static boolean canPost(Context c) {
        return permissionGranted(c) && !systemBlocked(c);
    }

    /** Permission state reported to the dashboard ack: "granted" (runtime permission) or "denied". */
    static String permissionState(Context c) {
        return permissionGranted(c) ? "granted" : "denied";
    }

    /**
     * True while the device is locked (keyguard showing). Fails closed: an unknown lock state
     * is treated as locked so alert details stay hidden.
     */
    static boolean screenLocked(Context c) {
        if (c == null) return true;
        try {
            KeyguardManager km = (KeyguardManager) c.getSystemService(Context.KEYGUARD_SERVICE);
            if (km == null) return true;
            return km.isDeviceLocked();
        } catch (Throwable t) {
            return true;
        }
    }

    /**
     * Build and post one wallet alert notification. The text comes from
     * {@link WalletAlertsPolicy#build}: generic (no amounts/addresses/ids) while the screen is
     * locked, kind label + display amount when unlocked. The notification always carries
     * VISIBILITY_SECRET and a generic public version ({@link WalletAlertsPolicy#publicVersion})
     * so the lock screen and any public surface show only "Z0 wallet activity" + a kind-only
     * sentence. Tapping it opens {@link DashboardActivity} with {@code EXTRA_OPEN_ALERTS}.
     * Returns the notification id used (NOTIF_ID_BASE + kind index) or -1 when permission is
     * denied, the kind is unknown or posting failed. Never throws.
     */
    static int post(Context c, WalletAlertsPolicy.Alert a, boolean permissionGranted, boolean screenLocked) {
        try {
            if (c == null || a == null) return -1;
            WalletAlertsPolicy.Content content = WalletAlertsPolicy.build(a, screenLocked, permissionGranted);
            if (content == null) return -1;
            if (!permissionGranted) return -1;
            WalletAlertsPolicy.Content pub = WalletAlertsPolicy.publicVersion(a);
            if (pub == null) return -1;
            NotificationManager nm = (NotificationManager) c.getSystemService(Context.NOTIFICATION_SERVICE);
            if (nm == null) return -1;
            ensureChannel(c);
            Intent open = new Intent(c, DashboardActivity.class);
            open.setAction(Intent.ACTION_MAIN);
            open.addCategory(Intent.CATEGORY_LAUNCHER);
            open.putExtra(DashboardActivity.EXTRA_OPEN_ALERTS, true);
            open.addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP | Intent.FLAG_ACTIVITY_CLEAR_TOP);
            PendingIntent pi = PendingIntent.getActivity(c, content.notificationId, open,
                    PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
            // Generic public version: shown instead of the detail text on the lock screen and
            // wherever Android renders the public version (never an amount/address/id).
            Notification pubNotif = new Notification.Builder(c, WalletAlertsPolicy.CHANNEL_ID)
                    .setSmallIcon(android.R.drawable.ic_dialog_info)
                    .setContentTitle(pub.title)
                    .setContentText(pub.body)
                    .setVisibility(Notification.VISIBILITY_SECRET)
                    .setLocalOnly(true)
                    .build();
            long whenMs = System.currentTimeMillis();
            if (a.at > 0 && a.at <= 253402300799L) whenMs = a.at * 1000L; // unix seconds -> ms (bounded)
            Notification n = new Notification.Builder(c, WalletAlertsPolicy.CHANNEL_ID)
                    .setSmallIcon(android.R.drawable.ic_dialog_info)
                    .setContentTitle(content.title)
                    .setContentText(content.body)
                    .setVisibility(Notification.VISIBILITY_SECRET)
                    .setPublicVersion(pubNotif)
                    .setLocalOnly(true)
                    .setAutoCancel(true)
                    .setCategory(Notification.CATEGORY_EVENT)
                    .setShowWhen(true)
                    .setWhen(whenMs)
                    .setContentIntent(pi)
                    .build();
            nm.notify(content.notificationId, n);
            return content.notificationId;
        } catch (Throwable t) {
            return -1;
        }
    }
}
