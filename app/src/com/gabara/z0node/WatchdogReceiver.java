package com.gabara.z0node;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.os.Build;

import java.io.File;

/**
 * Periodic alarm (scheduled by NodeService every 15 min, inexact, waking) that re-arms the
 * sticky foreground service if Android or an OEM battery manager dropped the app process and
 * the normal START_STICKY restart did not happen. Idempotent: if the service is already
 * running, onStartCommand just refreshes the notification. Skipped while the owner has chosen
 * "Stop All Services" (files/z0/run/user-stopped); WP2 C2 (F085): the alarm start is tagged
 * EXTRA_ALARM so NodeService re-checks the marker atomically and a racing alarm can never
 * clear a user stop.
 */
public class WatchdogReceiver extends BroadcastReceiver {
    @Override
    public void onReceive(Context context, Intent intent) {
        if (new File(new File(context.getFilesDir(), "z0/run"), "user-stopped").exists()) return;
        Intent svc = new Intent(context, NodeService.class);
        svc.setAction(NodeService.ACTION_START);
        svc.putExtra(NodeService.EXTRA_ALARM, true);
        try {
            if (Build.VERSION.SDK_INT >= 26) context.startForegroundService(svc);
            else context.startService(svc);
        } catch (Throwable ignored) {
            // ForegroundServiceStartNotAllowedException etc. on OEM ROMs; nothing else to do
        }
    }
}
