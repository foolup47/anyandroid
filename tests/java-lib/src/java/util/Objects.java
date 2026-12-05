package java.util;

/** Written from the public API documentation. */
public final class Objects {
    private Objects() {
    }

    public static boolean equals(Object a, Object b) {
        if (a == b) return true;
        if (a == null) return false;
        return a.equals(b);
    }

    public static int hashCode(Object o) {
        return o == null ? 0 : o.hashCode();
    }

    public static String toString(Object o) {
        return o == null ? "null" : o.toString();
    }

    public static <T> T requireNonNull(T o) {
        if (o == null) throw new NullPointerException();
        return o;
    }
}
