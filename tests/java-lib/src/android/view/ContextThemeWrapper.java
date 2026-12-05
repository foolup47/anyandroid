package android.view;

import android.content.Context;
import android.content.ContextWrapper;

/** Simplified: themes are not implemented (M4), so this only keeps the class chain apps expect. */
public class ContextThemeWrapper extends ContextWrapper {
    public ContextThemeWrapper() {
        super(null);
    }

    public void setTheme(int resid) {
        throw new UnsupportedOperationException("android.view.ContextThemeWrapper#setTheme is not implemented in AnyAndroid (M4)");
    }
}
