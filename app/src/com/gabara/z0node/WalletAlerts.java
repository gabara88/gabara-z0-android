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
 * importance, PRIVATE lock-screen visibility), the runtime permission / lock-state probes and
 * posting one notification. Every text and dedupe decision comes from
 * {@link WalletAlertsPolicy}, which is pure Java and host-tested.
 *
 * Locked-screen privacy: the channel is PRIVATE and each notification is PRIVATE, and the
 * policy text itself is generic whenever the screen is locked (no amounts, addresses, txids,
 * heights or ids), so a lock-screen redaction setting can never expose details. Public/locked
 * text is always "Z0 wallet activity" + a kind-only sentence.
 *
 * Denied POST_NOTIFICATIONS (Android 13+): permissionGranted() returns false, post() returns
 * -1 and nothing is sent to the system; the caller keeps the event in the in-app history
 * (WalletAlertsPolicy.Log). post() never throws.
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
     * locked, kind label + synthetic amount when unlocked. Returns the notification id used
     * (NOTIF_ID_BASE + kind index) or -1 when permission is denied, the kind is unknown or
     * posting failed. Never throws.
     */
    static int post(Context c, WalletAlertsPolicy.Alert a, boolean permissionGranted, boolean screenLocked) {
        try {
            if (c == null || a == null) return -1;
            WalletAlertsPolicy.Content content = WalletAlertsPolicy.build(a, screenLocked, permissionGranted);
            if (content == null) return -1;
            if (!permissionGranted) return -1;
            NotificationManager nm = (NotificationManager) c.getSystemService(Context.NOTIFICATION_SERVICE);
            if (nm == null) return -1;
            ensureChannel(c);
            Intent open = new Intent(c, MainActivity.class);
            PendingIntent pi = PendingIntent.getActivity(c, content.notificationId, open,
                    PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
            Notification n = new Notification.Builder(c, WalletAlertsPolicy.CHANNEL_ID)
                    .setSmallIcon(android.R.drawable.ic_dialog_info)
                    .setContentTitle(content.title)
                    .setContentText(content.body)
                    .setVisibility(Notification.VISIBILITY_SECRET)
                    .setLocalOnly(true)
                    .setAutoCancel(true)
                    .setContentIntent(pi)
                    .build();
            nm.notify(content.notificationId, n);
            return content.notificationId;
        } catch (Throwable t) {
            return -1;
        }
    }
}
