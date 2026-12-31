package android.app;

import android.content.Context;
import android.content.Intent;
import android.content.IntentSender;

/** Host-test stub of android.app.PendingIntent (tests/host only; never compiled into the APK). */
public class PendingIntent {
    public static final int FLAG_UPDATE_CURRENT = 0x08000000;
    public static final int FLAG_MUTABLE = 0x02000000;
    public static int broadcastsCreated = 0;
    public static Intent lastIntent = null;

    public static PendingIntent getBroadcast(Context context, int requestCode, Intent intent, int flags) {
        broadcastsCreated++;
        lastIntent = intent;
        return new PendingIntent();
    }

    public IntentSender getIntentSender() {
        return new IntentSender();
    }
}
