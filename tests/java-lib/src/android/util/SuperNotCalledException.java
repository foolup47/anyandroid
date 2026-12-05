package android.util;

/** Thrown when a lifecycle override does not call through to its super method. */
public class SuperNotCalledException extends AndroidRuntimeException {
    public SuperNotCalledException(String msg) {
        super(msg);
    }
}
