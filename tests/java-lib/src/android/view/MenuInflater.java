package android.view;

import android.content.Context;

/**
 * Simplified MenuInflater (written for AnyAndroid, not copied from AOSP).
 *
 * {@link #inflate(int, Menu)} throws, and does not warn and return: a menu that came back empty would
 * be a menu this platform pretended to build, and the app would fail later at the first
 * {@code findItem}, where the cause is no longer visible. The exception type is
 * {@link UnsupportedOperationException}, which is the type the JDK documents for "the requested
 * operation is not supported", and that is exactly what this is: a menu resource is compiled XML and
 * the resource bridge this VM offers Java answers strings, string arrays, styles and identifiers, and
 * no XML. The message names the resource id that was asked for and the reason. compat/tracker.json
 * lists the missing piece, and A1's report records the member as unsupported rather than implemented.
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
        if (menu == null) {
            throw new NullPointerException("the menu to inflate into is null");
        }
        throw new UnsupportedOperationException(
                "android.view.MenuInflater#inflate: menu resource 0x"
                        + Integer.toHexString(menuRes)
                        + " was not inflated: compiled menu XML is not supported by the resource bridge in AnyAndroid yet");
    }
}
