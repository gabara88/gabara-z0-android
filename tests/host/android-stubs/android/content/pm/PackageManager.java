package android.content.pm;

/** Host-test stub of android.content.pm.PackageManager (tests/host only; never compiled into the APK). */
public abstract class PackageManager {
    public static final int GET_SIGNING_CERTIFICATES = 0x08000000;

    public static class NameNotFoundException extends Exception {
        public NameNotFoundException() {
            super("name not found");
        }
    }

    public abstract PackageInfo getPackageArchiveInfo(String archiveFilePath, int flags);

    public abstract PackageInfo getPackageInfo(String packageName, int flags) throws NameNotFoundException;

    public abstract boolean canRequestPackageInstalls();

    public abstract PackageInstaller getPackageInstaller();
}
