package com.gabara.z0node;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageInstaller;

import java.io.File;
import java.io.FileOutputStream;
import java.nio.charset.StandardCharsets;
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
 *
 * WP4 F144: every result is also written to run/app-update-install.json (status, status_name,
 * message, ok, text, at) via an atomic temp file + rename, so the dashboard can show the owner
 * why an update was cancelled or failed instead of only logging it.
 * WP4 F147: a final (non-pending) result clears the install-pending marker run/update.pending
 * (the app is not going to restart for this install), so wallet operations resume.
 * WP4 F100: a final result also deletes the verified update files (update.apk /
 * update.apk.verified / update.apk.tmp) — after a cancel or failure the stored APK is removed
 * and the owner downloads again before retrying.
 */
public class UpdateInstallReceiver extends BroadcastReceiver {
    @Override
    public void onReceive(Context context, Intent intent) {
        int status = intent == null ? PackageInstaller.STATUS_FAILURE : intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
        String msg = intent == null ? "" : String.valueOf(intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE));
        try {
            File logs = new File(new File(context.getFilesDir(), "z0"), "logs");
            logs.mkdirs();
            String line = new SimpleDateFormat("yyyy-MM-dd HH:mm:ss", Locale.US).format(new Date()) + " update install result: status=" + status + (msg == null || msg.isEmpty() || msg.equals("null") ? "" : " " + msg) + "\n";
            try (FileOutputStream os = new FileOutputStream(new File(logs, "update-install.log"), true)) {
                os.write(line.getBytes("UTF-8"));
            }
        } catch (Throwable ignored) {
        }
        try {
            File z0 = new File(context.getFilesDir(), "z0");
            File run = new File(z0, "run");
            run.mkdirs();
            long nowSecs = System.currentTimeMillis() / 1000L;
            String body = AppUpdate.installOutcomeJson(status, msg, nowSecs);
            File tmp = new File(run, "app-update-install.json.tmp");
            File dst = new File(run, "app-update-install.json");
            try (FileOutputStream os = new FileOutputStream(tmp)) {
                os.write(body.getBytes(StandardCharsets.UTF_8));
            }
            if (!tmp.renameTo(dst)) {
                tmp.delete();
            }
            if (status != PackageInstaller.STATUS_PENDING_USER_ACTION) {
                // Final result: the install will not happen in this session (success replaces
                // the process; cancel/failure leaves the old version running).
                new File(run, "update.pending").delete();
                AppUpdate.deleteUpdateFiles(new File(z0, "updates"));
            }
        } catch (Throwable ignored) {
        }
        if (intent == null) return;
        try {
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
