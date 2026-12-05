package android.util;

/** Written from the public API documentation. */
public class AndroidRuntimeException extends RuntimeException {
    public AndroidRuntimeException() {
        super();
    }

    public AndroidRuntimeException(String name) {
        super(name);
    }

    public AndroidRuntimeException(String name, Throwable cause) {
        super(name, cause);
    }

    public AndroidRuntimeException(Exception cause) {
        super(cause);
    }
}
