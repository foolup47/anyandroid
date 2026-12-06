package android.view;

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

    /**
     * AnyAndroid internal: a view the app constructed in Java rather than inflated. The host makes a
     * node with this kind and returns its handle. kind: 0 plain View, 1 LinearLayout, 2 TextView
     * (EditText is one), 3 Button. The node has no parent, because adding a view to a container is
     * not implemented.
     */
    public static native int create(int kind);

    /** AnyAndroid internal: puts child inside parent at index (-1 appends), returns the index. */
    static native int addChild(int parent, int child, int index);

    static native boolean removeChild(int parent, int child);

    static native boolean removeChildAt(int parent, int index);

    static native void removeAllChildren(int parent);

    static native int findById(int id);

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
            switch (kind(h)) {
                case 1:
                    v = new android.widget.LinearLayout(h);
                    break;
                case 2:
                    v = new android.widget.TextView(h);
                    break;
                case 3:
                    v = new android.widget.Button(h);
                    break;
                case 4:
                    v = new android.widget.ScrollView(h);
                    break;
                case 5:
                    v = new android.widget.HorizontalScrollView(h);
                    break;
                case 6:
                    v = new android.widget.SeekBar(h);
                    break;
                default:
                    v = new View(h);
            }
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
