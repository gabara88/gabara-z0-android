package com.gabara.z0node;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageInstaller;

import java.io.File;
import java.io.FileOutputStream;
import java.text.SimpleDateFormat;
import java.util.Date;
import java.util.Locale;

/**
 * Receives the result of the PackageInstaller session for an app update.
 *
 * On Android 12+ (API 31+) the session is committed with USER_ACTION_REQUIRED, so the system
 * first answers STATUS_PENDING_USER_ACTION and delivers the installer's confirmation screen as
 * an Intent in {@link Intent#EXTRA_INTENT}. That Intent must be started from here — otherwise
 * the system dialog never appears and the update stalls at "Android is asking you to confirm".
 * After the user confirms (or the install finishes) the status is logged; the app is normally
 * restarted by Android after a successful in-place update.
 */
public class UpdateInstallReceiver extends BroadcastReceiver {
    @Override
    public void onReceive(Context context, Intent intent) {
        try {
            int status = intent == null ? PackageInstaller.STATUS_FAILURE : intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
            String msg = intent == null ? "" : String.valueOf(intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE));
            File logs = new File(new File(context.getFilesDir(), "z0"), "logs");
            logs.mkdirs();
            String line = new SimpleDateFormat("yyyy-MM-dd HH:mm:ss", Locale.US).format(new Date()) + " update install result: status=" + status + (msg == null || msg.isEmpty() || msg.equals("null") ? "" : " " + msg) + "\n";
            try (FileOutputStream os = new FileOutputStream(new File(logs, "update-install.log"), true)) {
                os.write(line.getBytes("UTF-8"));
            }
        } catch (Throwable ignored) {
        }
        if (intent == null) return;
        try {
            int status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
            if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
                Intent confirm = intent.getParcelableExtra(Intent.EXTRA_INTENT);
                if (confirm != null) {
                    confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                    context.startActivity(confirm);
                }
            }
        } catch (Throwable ignored) {
        }
    }
}
