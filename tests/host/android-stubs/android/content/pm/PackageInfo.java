package android.content.pm;

/** Host-test stub of android.content.pm.PackageInfo (tests/host only; never compiled into the APK). */
public class PackageInfo {
    public String packageName;
    public long longVersionCode = 1;
    public String versionName;
    public SigningInfo signingInfo;

    public long getLongVersionCode() {
        return longVersionCode;
    }
}
