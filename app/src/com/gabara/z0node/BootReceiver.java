package com.gabara.z0node;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

import java.io.File;

/** Starts the node service after a reboot (BOOT_COMPLETED) and after the app is updated
 *  (MY_PACKAGE_REPLACED). Android 12+ allows a foreground service to be started from these
 *  broadcasts (they are explicit exemptions of the background-FGS-start restriction).
 *  If the owner chose "Stop All Services" (files/z0/run/user-stopped), nothing is started until
 *  the app is opened again. */
public class BootReceiver extends BroadcastReceiver {
    @Override
    public void onReceive(Context context, Intent intent) {
        String a = intent == null ? "" : String.valueOf(intent.getAction());
        if (a.equals(Intent.ACTION_BOOT_COMPLETED)
                || a.equals("android.intent.action.QUICKBOOT_POWERON")
                || a.equals(Intent.ACTION_MY_PACKAGE_REPLACED)) {
            if (new File(new File(context.getFilesDir(), "z0/run"), "user-stopped").exists()) return;
            try {
                Intent svc = new Intent(context, NodeService.class);
                svc.setAction(NodeService.ACTION_START);
                context.startForegroundService(svc);
            } catch (Throwable t) {
                // last resort: nothing else we can do from a receiver
            }
        }
    }
}
