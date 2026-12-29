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

/** Receives the result of the PackageInstaller session for an app update and logs it (the app
 *  is normally restarted by Android after a successful in-place update). */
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
    }
}
