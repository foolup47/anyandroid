package anyandroid.fixture;

/**
 * The Java side of the native dispatch fixture: one native method, called two ways, and the assertion that a
 * missing library and a missing symbol both arrive as java.lang.UnsatisfiedLinkError.
 *
 * The native method is declared once, so there is exactly one symbol the C side has to export:
 * Java_anyandroid_fixture_NativeProbe_probeAdd. No underscores in the package, class or method name, so
 * standard JNI mangling needs no escaping.
 */
public final class NativeProbe {
    private NativeProbe() {}

    /** The one native method. It returns a value derived from its arguments, not a constant. */
    public static native int probeAdd(int a, int b);

    /** The direct call: a static invoke resolved in this class. */
    public static int direct(int a, int b) {
        return probeAdd(a, b);
    }

    /** The same native method reached from another class, so the resolution goes by name. */
    public static int viaOther(int a, int b) {
        return Caller.call(a, b);
    }

    /**
     * Calls the native method and reports what came back, or the class name of the Throwable that arrived.
     * The catch is untyped on purpose: the class may not resolve as a catch type on this boot classpath, so
     * what is asserted is the runtime class name and the message, not the declared type.
     */
    public static String outcome(int a, int b) {
        try {
            return "value " + direct(a, b);
        } catch (Throwable t) {
            return "throwable " + t.getClass().getName() + " " + String.valueOf(t.getMessage());
        }
    }

    /**
     * The library half of the assertion: a library name that cannot exist, loaded from Java, so the missing
     * library cause is reported the same way the missing symbol cause is rather than only from the CLI.
     */
    public static String libraryOutcome(String name) {
        try {
            System.loadLibrary(name);
            return "loaded " + name;
        } catch (Throwable t) {
            return "throwable " + t.getClass().getName() + " " + String.valueOf(t.getMessage());
        }
    }
}
