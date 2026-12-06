package android.content.res;

/**
 * Simplified Configuration (written for AnyAndroid, not copied from AOSP). Only the fields an app
 * reads to pick resources are filled in, from the same default window as DisplayMetrics; locale and
 * screen-size buckets beyond the defaults are not modelled yet.
 */
public class Configuration {
    public static final int ORIENTATION_UNDEFINED = 0;
    public static final int ORIENTATION_PORTRAIT = 1;
    public static final int ORIENTATION_LANDSCAPE = 2;
    public static final int SCREENLAYOUT_SIZE_MASK = 0x0f;
    public static final int SCREENLAYOUT_SIZE_NORMAL = 0x02;
    public static final int SCREENLAYOUT_LONG_MASK = 0x30;
    public static final int SCREENLAYOUT_LONG_NO = 0x10;
    public static final int TOUCHSCREEN_FINGER = 3;
    public static final int KEYBOARD_NOKEYS = 1;
    public static final int KEYBOARDHIDDEN_YES = 2;
    public static final int HARDKEYBOARDHIDDEN_YES = 2;
    public static final int NAVIGATION_NONAV = 1;
    public static final int NAVIGATIONHIDDEN_YES = 2;

    public int orientation;
    public int screenWidthDp;
    public int screenHeightDp;
    public int smallestScreenWidthDp;
    public int densityDpi;
    public int screenLayout;
    public int touchscreen;
    public int keyboard;
    public int keyboardHidden;
    public int hardKeyboardHidden;
    public int navigation;
    public int navigationHidden;
    public static final int UI_MODE_TYPE_MASK = 0x0f;
    public static final int UI_MODE_TYPE_NORMAL = 0x01;
    public static final int UI_MODE_NIGHT_MASK = 0x30;
    public static final int UI_MODE_NIGHT_NO = 0x10;

    public int uiMode;
    public int mcc;
    public int mnc;
    public float fontScale = 1f;

    public Configuration() {
        setToDefaults();
    }

    public void setToDefaults() {
        orientation = ORIENTATION_UNDEFINED;
        screenWidthDp = 360;
        screenHeightDp = 800;
        smallestScreenWidthDp = 360;
        densityDpi = DisplayMetrics.DENSITY_DEFAULT;
        screenLayout = SCREENLAYOUT_SIZE_NORMAL | SCREENLAYOUT_LONG_NO;
        touchscreen = TOUCHSCREEN_FINGER;
        keyboard = KEYBOARD_NOKEYS;
        keyboardHidden = KEYBOARDHIDDEN_YES;
        hardKeyboardHidden = HARDKEYBOARDHIDDEN_YES;
        navigation = NAVIGATION_NONAV;
        navigationHidden = NAVIGATIONHIDDEN_YES;
        uiMode = UI_MODE_TYPE_NORMAL | UI_MODE_NIGHT_NO;
        mcc = 0;
        mnc = 0;
        fontScale = 1f;
    }

    public String toString() {
        return "{" + screenWidthDp + "x" + screenHeightDp + " sw" + smallestScreenWidthDp
                + " dpi" + densityDpi + "}";
    }
}
