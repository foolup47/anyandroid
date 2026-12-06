package android.view;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * Simplified ViewTreeObserver (written for AnyAndroid from the public API documentation). One
 * observer belongs to a whole view tree: every view in the tree returns the same one, so a listener
 * added through any of them lands in the same list. The host reports a finished layout pass by
 * calling {@link #dispatchAll()}, which is what makes the listeners run.
 */
public final class ViewTreeObserver {
    public interface OnGlobalLayoutListener {
        void onGlobalLayout();
    }

    public interface OnScrollChangedListener {
        void onScrollChanged();
    }

    /** One observer per view tree, keyed by the handle of the tree's root. */
    private static final Map<Integer, ViewTreeObserver> PER_TREE = new HashMap<Integer, ViewTreeObserver>();

    /** The observer of the tree whose root has this handle, created the first time it is asked for. */
    static ViewTreeObserver of(int rootHandle) {
        ViewTreeObserver o = PER_TREE.get(Integer.valueOf(rootHandle));
        if (o == null) {
            o = new ViewTreeObserver();
            PER_TREE.put(Integer.valueOf(rootHandle), o);
        }
        return o;
    }

    private final List<OnGlobalLayoutListener> layoutListeners = new ArrayList<OnGlobalLayoutListener>();
    private final List<OnScrollChangedListener> scrollListeners = new ArrayList<OnScrollChangedListener>();

    ViewTreeObserver() {
    }

    public void addOnGlobalLayoutListener(OnGlobalLayoutListener listener) {
        if (listener != null) layoutListeners.add(listener);
    }

    public void addOnScrollChangedListener(OnScrollChangedListener listener) {
        // stored, not called: the listener is kept and never called, because nothing reports a scroll to Java yet
        scrollListeners.add(listener);
    }

    /**
     * Removes a global layout listener. The framework tolerates a listener removing itself from
     * inside its own callback, which {@link #dispatchOnGlobalLayout()} allows by iterating a copy.
     */
    public void removeOnGlobalLayoutListener(OnGlobalLayoutListener victim) {
        layoutListeners.remove(victim);
    }

    /** Runs every global layout listener once, over a copy, and returns how many were run. */
    public int dispatchOnGlobalLayout() {
        List<OnGlobalLayoutListener> copy = new ArrayList<OnGlobalLayoutListener>(layoutListeners);
        int ran = 0;
        for (int i = 0; i < copy.size(); i++) {
            OnGlobalLayoutListener l = copy.get(i);
            l.onGlobalLayout();
            ran++;
        }
        return ran;
    }

    /** AnyAndroid internal: the host reports a finished layout pass to every tree it holds. */
    public static int dispatchAll() {
        int ran = 0;
        List<ViewTreeObserver> all = new ArrayList<ViewTreeObserver>(PER_TREE.values());
        for (int i = 0; i < all.size(); i++) {
            ran += all.get(i).dispatchOnGlobalLayout();
        }
        return ran;
    }
}
