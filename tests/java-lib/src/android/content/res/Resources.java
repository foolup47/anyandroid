package android.content.res;

/**
 * Simplified Resources (written for AnyAndroid, not copied from AOSP): the configuration and
 * display metrics an app reads on its way up. The resource lookups themselves (strings, drawables,
 * layouts) are not wired to the resource table yet and throw a named exception, so an app that
 * needs one fails loudly and compat/tracker.json lists it.
 */
public class Resources {
    private final Configuration configuration = new Configuration();
    private final DisplayMetrics metrics = new DisplayMetrics();

    public Resources() {
    }

    public Configuration getConfiguration() {
        return configuration;
    }

    public DisplayMetrics getDisplayMetrics() {
        return metrics;
    }

    public String getString(int id) {
        String s = hostString(id);
        if (s == null) throw new NotFoundException("String resource ID #" + id);
        return s;
    }

    public String[] getStringArray(int id) {
        String[] a = hostStringArray(id);
        if (a == null) throw new NotFoundException("String array resource ID #" + id);
        return a;
    }

    public CharSequence getText(int id) {
        throw new UnsupportedOperationException("android.content.res.Resources#getText(" + id + ") is not implemented in AnyAndroid (needs the resource table in the Java shim)");
    }

    public Object getDrawable(int id) {
        throw new UnsupportedOperationException("android.content.res.Resources#getDrawable(" + id + ") is not implemented in AnyAndroid");
    }

    public int getIdentifier(String name, String defType, String defPackage) {
        return hostIdentifier(name, defType, defPackage);
    }

    // The host's resource table. Each returns null (or -1) when the id is not that kind of value,
    // which the methods above turn into a NotFoundException, as Android does.

    private static native String hostString(int id);

    private static native String[] hostStringArray(int id);

    private static native int hostIdentifier(String name, String defType, String defPackage);

    public static class NotFoundException extends RuntimeException {
        public NotFoundException(String name) {
            super(name);
        }
    }

    public float getDimension(int id) {
        throw new UnsupportedOperationException("android.content.res.Resources#getDimension(" + id + ") is not implemented in AnyAndroid");
    }

    public int getDimensionPixelSize(int id) {
        throw new UnsupportedOperationException("android.content.res.Resources#getDimensionPixelSize(" + id + ") is not implemented in AnyAndroid");
    }
}
