package android.view;

import android.widget.WidgetKinds;

import java.util.HashMap;

/**
 * The bridge from Java views to the host's view tree (written for AnyAndroid). Every view is an
 * integer handle into the tree the host inflated; the natives below read and change it. Wrapper
 * objects are created on first use and kept, so findViewById returns the same object each time,
 * as Android does.
 */
public final class ViewHost {
    private ViewHost() {
    }

    static native int inflate(int layoutId);

    /** The focused view's handle, or -1. One focus per window, as a device has one. */
    private static int focused = -1;

    static boolean isFocused(int handle) {
        return handle >= 0 && handle == focused;
    }

    /**
     * AnyAndroid internal: the host's view tree records the focus too, because a focused editor draws
     * a caret there (docs/DECISIONS.md entry 72).
     */
    static native void setFocused(int handle);

    /** AnyAndroid internal: focus a view, and answer 1 (the host reports what it did). */
    public static int focus(int handle) {
        focused = handle;
        setFocused(handle);
        return handle >= 0 ? 1 : 0;
    }

    static boolean requestFocus(int handle) {
        focused = handle;
        setFocused(handle);
        return true;
    }

    /**
     * AnyAndroid internal: deliver one typed character to a view through its own dispatch path, and
     * return 1 when the view consumed it. The host calls this with the character it was asked to type;
     * the character travels in the KeyEvent, so the view decides what to do with it.
     */
    public static int dispatchKey(int handle, int code) {
        View v = wrap(handle);
        if (v == null) {
            return 0;
        }
        boolean down = v.dispatchKeyEvent(new KeyEvent(KeyEvent.ACTION_DOWN, code, code));
        v.dispatchKeyEvent(new KeyEvent(KeyEvent.ACTION_UP, code, code));
        return down ? 1 : 0;
    }

    /**
     * AnyAndroid internal: a view the app constructed in Java rather than inflated. The host makes a
     * node with this kind and returns its handle. The kinds are the WidgetKinds constants, generated
     * from crates/ui/src/view_kinds.rs: each class has its own, and EditText is not a TextView's.
     * The node has no parent, because adding a view to a container is not implemented.
     */
    public static native int create(int kind);

    /** AnyAndroid internal: puts child inside parent at index (-1 appends), returns the index. */
    static native int addChild(int parent, int child, int index);

    static native boolean removeChild(int parent, int child);

    static native boolean removeChildAt(int parent, int index);

    static native void removeAllChildren(int parent);

    static native int findById(int id);

    /**
     * AnyAndroid internal: the action bar's node, or -1 when the host has no window. The bar exists
     * from the moment the window does, before any content, because an activity asks for it in
     * onCreate and may set its custom view before it inflates anything.
     */
    static native int bar();

    /** AnyAndroid internal: stored on the bar, not drawn (the custom view replaces the title). */
    public static native void barSetSubtitle(String subtitle);

    public static native void barSetHomeAsUp(boolean enabled);

    public static native void barSetShowCustom(boolean enabled);

    /** AnyAndroid internal: inflate a layout into the bar's content region; returns its handle. */
    public static native int barSetCustomView(int layoutId);

    static native int barCustomView();

    /** AnyAndroid internal: the bar's custom view, wrapped, or null when none is set. */
    public static View customView() {
        int h = barCustomView();
        return h < 0 ? null : wrap(h);
    }

    static native int kind(int handle);

    static native int idOf(int handle);

    static native int parent(int handle);

    static native int childCount(int handle);

    static native int childAt(int handle, int index);

    static native int left(int handle);

    static native int top(int handle);

    static native int width(int handle);

    static native int height(int handle);

    static native boolean isEnabled(int handle);

    public static native String getText(int handle);

    public static native void setText(int handle, String text);

    private static HashMap<Integer, View> wrappers = new HashMap<Integer, View>();
    /**
     * The objects the app built itself, by handle. They outlive setContentView: a view the app holds
     * a reference to must come back from getChildAt as that same object, as it does on Android.
     */
    private static HashMap<Integer, View> created = new HashMap<Integer, View>();
    private static int rootHandle = -1;

    /** Activity.setContentView(layoutResId). */
    public static void setContentView(int layoutId) {
        wrappers.clear();
        rootHandle = inflate(layoutId);
    }

    public static View root() {
        return rootHandle < 0 ? null : wrap(rootHandle);
    }

    public static View findViewById(int id) {
        int h = findById(id);
        return h < 0 ? null : wrap(h);
    }

    /** AnyAndroid internal: a view the app built in code, so wrap returns this object, not a copy. */
    static void register(View v) {
        created.put(v.handle, v);
    }

    static View wrap(int h) {
        if (h < 0) return null;
        View mine = created.get(h);
        if (mine != null) return mine;
        View v = wrappers.get(h);
        if (v == null) {
            int k = kind(h);
            // The kind-to-class table is generated from crates/ui/src/view_kinds.rs, so a class cannot
            // be added on one side only. A plain View is the one class this package makes (its handle
            // constructor is not reachable from android.widget); every other kind is the widget
            // package's own factory.
            v = k == WidgetKinds.KIND_VIEW ? new View(h) : WidgetKinds.wrap(h, k);
            wrappers.put(h, v);
        }
        return v;
    }

    /**
     * The host calls this for a mouse event, in window pixels. action is a MotionEvent ACTION_*.
     * Returns whether a view handled it.
     */
    public static boolean dispatchTouch(int action, float x, float y, long downTime, long eventTime) {
        View r = root();
        if (r == null) return false;
        MotionEvent e = MotionEvent.obtain(downTime, eventTime, action, x, y, 0);
        return r.dispatchTouchEvent(e);
    }
}
