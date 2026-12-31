package android.content;

import android.content.pm.PackageManager;

import java.io.File;

/** Host-test stub of android.content.Context (tests/host only; never compiled into the APK). */
public abstract class Context {
    public abstract File getFilesDir();

    public abstract String getPackageName();

    public abstract PackageManager getPackageManager();
}
