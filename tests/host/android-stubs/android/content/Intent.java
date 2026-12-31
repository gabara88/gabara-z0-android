package android.content;

/** Host-test stub of android.content.Intent (tests/host only; never compiled into the APK). */
public class Intent {
    public Class<?> componentClass;
    public String packageName;

    public Intent() {
    }

    public Intent(Context packageContext, Class<?> cls) {
        this.componentClass = cls;
    }

    public Intent setPackage(String packageName) {
        this.packageName = packageName;
        return this;
    }
}
