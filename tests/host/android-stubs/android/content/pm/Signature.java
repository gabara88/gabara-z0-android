package android.content.pm;

/** Host-test stub of android.content.pm.Signature (tests/host only; never compiled into the APK). */
public final class Signature {
    private final byte[] bytes;

    public Signature(byte[] signature) {
        this.bytes = signature.clone();
    }

    public byte[] toByteArray() {
        return bytes.clone();
    }
}
