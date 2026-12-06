package android.view;

import android.content.Context;
import android.content.ContextWrapper;
import android.content.res.Resources;

/**
 * Simplified ContextThemeWrapper (written for AnyAndroid, not copied from AOSP): a context with its
 * own theme. `setTheme` records the style and drops the old theme, and `getTheme` builds it on first
 * use, which is the order apps rely on: the manifest theme is applied before any view is inflated.
 */
public class ContextThemeWrapper extends ContextWrapper {
    private int mThemeResource;
    private Resources.Theme mTheme;

    public ContextThemeWrapper() {
        super(null);
    }

    public ContextThemeWrapper(Context base, int themeResId) {
        super(base);
        mThemeResource = themeResId;
    }

    protected void onApplyThemeResource(Resources.Theme theme, int resid, boolean first) {
        theme.applyStyle(resid, true);
    }

    public void setTheme(int resid) {
        mThemeResource = resid;
        mTheme = null;
    }

    public Resources.Theme getTheme() {
        if (mTheme != null) return mTheme;
        mTheme = getResources().newTheme();
        onApplyThemeResource(mTheme, mThemeResource, true);
        return mTheme;
    }

    public int getThemeResId() {
        return mThemeResource;
    }
}
