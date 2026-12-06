package android.view;

import java.util.ArrayList;
import java.util.List;

/**
 * Simplified ViewTreeObserver (written for AnyAndroid from the public API documentation). It keeps
 * the listeners it is given. Nothing calls them yet, because the host has no hook that reports a
 * finished layout pass or a scroll to Java.
 */
public final class ViewTreeObserver {
    public interface OnGlobalLayoutListener {
        void onGlobalLayout();
    }

    public interface OnScrollChangedListener {
        void onScrollChanged();
    }

    private final List<OnGlobalLayoutListener> layoutListeners = new ArrayList<OnGlobalLayoutListener>();
    private final List<OnScrollChangedListener> scrollListeners = new ArrayList<OnScrollChangedListener>();

    ViewTreeObserver() {
    }

    public void addOnGlobalLayoutListener(OnGlobalLayoutListener listener) {
        // stored, not called: the listener is kept and never called, because nothing reports a layout pass to Java yet
        layoutListeners.add(listener);
    }

    public void addOnScrollChangedListener(OnScrollChangedListener listener) {
        // stored, not called: the listener is kept and never called, because nothing reports a scroll to Java yet
        scrollListeners.add(listener);
    }
}
