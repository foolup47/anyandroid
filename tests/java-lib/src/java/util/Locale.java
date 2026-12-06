package java.util;

/**
 * Simplified Locale (written for AnyAndroid from the public API documentation). A device's default
 * locale comes from the user's settings; this shim carries no language or country yet, because
 * nothing in it reads one: the formatter's conversions write ASCII digits whatever the locale says
 * (see String.format in the VM, docs/DECISIONS.md entry 58). It exists because the editor calls
 * Locale.getDefault() to pass into String.format, and that call has to resolve.
 */
public final class Locale {
    private static final Locale DEFAULT = new Locale();

    private Locale() {
    }

    public static Locale getDefault() {
        return DEFAULT;
    }
}
