package android.view;

import android.content.Context;

/**
 * Simplified MenuInflater (written for AnyAndroid, not copied from AOSP): the class and its
 * constructor exist so an app that inflates a menu XML gets a named message instead of a
 * class-not-found, which says what is missing. Reading a menu resource needs the compiled XML from
 * the resource table, and that is not wired yet; compat/tracker.json lists it.
 */
public class MenuInflater {
    private final Context mContext;

    public MenuInflater(Context context) {
        mContext = context;
    }

    public Context getContext() {
        return mContext;
    }

    public void inflate(int menuRes, Menu menu) {
        throw new UnsupportedOperationException(
                "android.view.MenuInflater#inflate is not implemented in AnyAndroid (needs compiled menu XML from the resource table)");
    }
}
