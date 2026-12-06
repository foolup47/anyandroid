package android.content.res;

/**
 * Simplified DisplayMetrics (written for AnyAndroid, not copied from AOSP): the window the app is
 * drawing into. The host does not feed the real window size in yet, so the values are the default
 * 360x800 dp window at 160 dpi; compat/tracker.json records that.
 */
public class DisplayMetrics {
    public static final int DENSITY_LOW = 120;
    public static final int DENSITY_MEDIUM = 160;
    public static final int DENSITY_HIGH = 240;
    public static final int DENSITY_XHIGH = 320;
    public static final int DENSITY_DEFAULT = DENSITY_MEDIUM;

    public int widthPixels;
    public int heightPixels;
    public float density;
    public int densityDpi;
    public float scaledDensity;
    public float xdpi;
    public float ydpi;

    public DisplayMetrics() {
        setToDefaults();
    }

    public void setToDefaults() {
        widthPixels = 360;
        heightPixels = 800;
        densityDpi = DENSITY_DEFAULT;
        density = densityDpi / 160f;
        scaledDensity = density;
        xdpi = densityDpi;
        ydpi = densityDpi;
    }

    public void setTo(DisplayMetrics other) {
        widthPixels = other.widthPixels;
        heightPixels = other.heightPixels;
        density = other.density;
        densityDpi = other.densityDpi;
        scaledDensity = other.scaledDensity;
        xdpi = other.xdpi;
        ydpi = other.ydpi;
    }

    public String toString() {
        return "DisplayMetrics{" + widthPixels + "x" + heightPixels + ", densityDpi=" + densityDpi + "}";
    }
}
