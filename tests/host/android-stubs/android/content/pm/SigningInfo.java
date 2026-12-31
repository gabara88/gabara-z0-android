package android.content.pm;

/** Host-test stub of android.content.pm.SigningInfo (tests/host only; never compiled into the APK). */
public final class SigningInfo {
    private final Signature[] signers;

    public SigningInfo(Signature... signers) {
        this.signers = signers;
    }

    public Signature[] getApkContentsSigners() {
        return signers;
    }
}
