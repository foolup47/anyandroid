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
        throw new UnsupportedOperationException("android.content.res.Resources#getString(" + id + ") is not implemented in AnyAndroid (needs the resource table in the Java shim)");
    }

    public CharSequence getText(int id) {
        throw new UnsupportedOperationException("android.content.res.Resources#getText(" + id + ") is not implemented in AnyAndroid (needs the resource table in the Java shim)");
    }

    public Object getDrawable(int id) {
        throw new UnsupportedOperationException("android.content.res.Resources#getDrawable(" + id + ") is not implemented in AnyAndroid");
    }

    public int getIdentifier(String name, String defType, String defPackage) {
        throw new UnsupportedOperationException("android.content.res.Resources#getIdentifier is not implemented in AnyAndroid");
    }

    public float getDimension(int id) {
        throw new UnsupportedOperationException("android.content.res.Resources#getDimension(" + id + ") is not implemented in AnyAndroid");
    }

    public int getDimensionPixelSize(int id) {
        throw new UnsupportedOperationException("android.content.res.Resources#getDimensionPixelSize(" + id + ") is not implemented in AnyAndroid");
    }
}
