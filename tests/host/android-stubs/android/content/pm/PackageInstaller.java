package android.content.pm;

import android.content.IntentSender;

import java.io.Closeable;
import java.io.IOException;
import java.io.OutputStream;

/** Host-test stub of android.content.pm.PackageInstaller (tests/host only; never compiled into the APK). */
public abstract class PackageInstaller {
    public static final int MODE_FULL_INSTALL = 1;

    public static class SessionParams {
        public static final int USER_ACTION_REQUIRED = 1;
        public static final int MODE_FULL_INSTALL = 1;
        public String appPackageName;
        public int userAction;

        public SessionParams(int mode) {
        }

        public void setAppPackageName(String packageName) {
            this.appPackageName = packageName;
        }

        public void setRequireUserAction(int userAction) {
            this.userAction = userAction;
        }
    }

    public static abstract class Session implements Closeable {
        public abstract OutputStream openWrite(String name, long offsetBytes, long lengthBytes) throws IOException;

        public abstract void fsync(OutputStream out) throws IOException;

        public abstract void commit(IntentSender statusReceiver);

        public void close() {
        }
    }

    public abstract int createSession(SessionParams params) throws IOException;

    public abstract Session openSession(int sessionId) throws IOException;

    public abstract void abandonSession(int sessionId);
}
