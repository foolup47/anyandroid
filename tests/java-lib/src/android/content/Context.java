package android.content;

import android.os.Looper;
import java.util.HashMap;

/**
 * Simplified Context (written for AnyAndroid, not copied from AOSP): what the host gives every
 * component. Shared preferences exist per app and name; resources, services and files are not
 * implemented and throw a named exception, so an app that needs one fails loudly and the tracker
 * lists it.
 */
public abstract class Context {
    public static final int MODE_PRIVATE = 0;
    public static final int MODE_WORLD_READABLE = 1;
    public static final int MODE_WORLD_WRITEABLE = 2;
    public static final int MODE_MULTI_PROCESS = 4;

    private static final HashMap<String, SharedPreferences> PREFS =
            new HashMap<String, SharedPreferences>();

    public abstract String getPackageName();

    public abstract Looper getMainLooper();

    public Context getApplicationContext() {
        return this;
    }

    public SharedPreferences getSharedPreferences(String name, int mode) {
        String key = getPackageName() + "/" + name;
        SharedPreferences prefs = PREFS.get(key);
        if (prefs == null) {
            prefs = new SharedPreferencesImpl(key);
            PREFS.put(key, prefs);
        }
        return prefs;
    }

    /** The inflater for menu resources. Reading one is not implemented yet, and says so. */
    public android.view.MenuInflater getMenuInflater() {
        return new android.view.MenuInflater(this);
    }

    public Object getSystemService(String name) {
        throw new UnsupportedOperationException("android.content.Context#getSystemService(" + name + ") is not implemented in AnyAndroid");
    }

    private android.content.res.Resources resources;
    private android.content.res.Resources.Theme theme;

    /**
     * This context's theme. Every context starts with an empty one; a style is applied with
     * {@link #setTheme}. The order attributes resolve in lives in Resources.Theme.
     */
    public android.content.res.Resources.Theme getTheme() {
        if (theme == null) theme = getResources().newTheme();
        return theme;
    }

    public void setTheme(int resid) {
        getTheme().applyStyle(resid, true);
    }

    public android.content.res.Resources getResources() {
        if (resources == null) resources = new android.content.res.Resources();
        return resources;
    }
}
