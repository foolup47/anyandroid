package android.os;

/** Time since boot, from the host clock. The host (or a test) sets it, so runs are deterministic. */
public final class SystemClock {
    private SystemClock() {
    }

    /** Native: milliseconds the host says have passed since this process started. */
    public static native long uptimeMillis();

    public static long elapsedRealtime() {
        return uptimeMillis();
    }
}
