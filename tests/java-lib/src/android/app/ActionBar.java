package android.app;

import android.view.View;
import android.view.ViewHost;

/**
 * Simplified ActionBar (written for AnyAndroid, not copied from AOSP). The window has one strip at
 * the top of the tree, and this object is the app's handle on it: a custom view set from a resource
 * id is inflated into the strip's content region, measured and drawn there.
 *
 * Stored and not drawn, because the strip draws only its background and its custom view:
 * {@link #setSubtitle}, {@link #setDisplayHomeAsUpEnabled} and {@link #setDisplayShowCustomEnabled}.
 * The tracker records all three as "stored, not drawn". The subtitle is not drawn even when there is
 * no custom view yet, because the app sets a custom view, and a custom view replaces the title and
 * the subtitle.
 *
 * The home-as-up indicator needs a theme drawable this build does not have: omitted, and named in
 * the tracker.
 */
public class ActionBar {
    private CharSequence subtitle;
    private boolean homeAsUp;
    private boolean showCustom;

    public ActionBar() {
    }

    public void setCustomView(int layoutResId) {
        ViewHost.barSetCustomView(layoutResId);
    }

    public View getCustomView() {
        return ViewHost.customView();
    }

    public void setSubtitle(CharSequence subtitle) {
        // stored, not drawn: the strip draws a background and a custom view, and a custom view
        // replaces the subtitle, so this value is remembered and nothing reads it. Drawing it needs
        // a title/subtitle text path in the bar's content region, which does not exist yet.
        this.subtitle = subtitle;
        ViewHost.barSetSubtitle(subtitle == null ? null : subtitle.toString());
    }

    public CharSequence getSubtitle() {
        return subtitle;
    }

    public void setDisplayHomeAsUpEnabled(boolean showHomeAsUp) {
        // stored, not drawn: the up indicator is a theme drawable this build does not have (omitted
        // and named in docs/DECISIONS.md entry 29), so the flag is remembered and draws nothing.
        this.homeAsUp = showHomeAsUp;
        ViewHost.barSetHomeAsUp(showHomeAsUp);
    }

    public boolean isShowing() {
        return true;
    }

    public void setDisplayShowCustomEnabled(boolean showCustom) {
        // stored, not drawn: the custom view is drawn whenever one is set, which is what this flag
        // would control; the flag itself changes no pixels.
        this.showCustom = showCustom;
        ViewHost.barSetShowCustom(showCustom);
    }

    /** AnyAndroid internal: what the app asked for, for the tests that pin the stored flags. */
    boolean homeAsUpRequested() {
        return homeAsUp;
    }

    /** AnyAndroid internal: see {@link #homeAsUpRequested}. */
    boolean showCustomRequested() {
        return showCustom;
    }
}
