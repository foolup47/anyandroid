package android.view;

import android.content.Context;
import android.os.Handler;
import android.os.Looper;
import android.widget.WidgetKinds;

/**
 * Simplified View (written for AnyAndroid, not copied from AOSP). The geometry, text and id live
 * in the host's native view tree; this class holds the listeners and the press state. A view can be
 * inflated from a layout or built in code with a constructor; either way the host holds a node and
 * this object keeps its handle, so both paths read and write the same tree.
 */
public class View {
    public interface OnClickListener {
        void onClick(View v);
    }

    public interface OnTouchListener {
        boolean onTouch(View v, MotionEvent event);
    }

    public interface OnFocusChangeListener {
        void onFocusChange(View v, boolean hasFocus);
    }

    public interface OnLongClickListener {
        boolean onLongClick(View v);
    }

    public static final int NO_ID = -1;

    final int handle;
    private OnClickListener clickListener;
    private OnTouchListener touchListener;
    private boolean clickable;
    private boolean pressed;
    private ViewGroup.LayoutParams layoutParams;

    /** AnyAndroid internal: the view's handle in the host's tree. */
    protected View(int handle) {
        this.handle = handle;
    }

    /**
     * A view built in code. The host makes a node for it and this object keeps the handle, so
     * setText, getText and the geometry calls read and write the same node an inflated view uses.
     * The node has no parent until something adds it, and adding a view to a container is not
     * implemented, so a view built in code is never drawn yet.
     */
    public View(Context context) {
        this.handle = ViewHost.create(viewKind());
        ViewHost.register(this);
    }

    /**
     * AnyAndroid internal: the node kind the host should make for this class. It is called from the
     * constructor above, so the subclass override is already in effect when the node is made: Java
     * dispatches a virtual call made during construction to the most derived override. That is what
     * this needs, and it is not a bug to be "fixed" by moving it into a field.
     */
    protected int viewKind() {
        return WidgetKinds.KIND_VIEW;
    }

    private OnFocusChangeListener focusChangeListener;
    private OnLongClickListener longClickListener;

    public void setOnLongClickListener(OnLongClickListener l) {
        // stored, not called: the listener is kept and never called, because MotionEvent has no
        // press duration to report a long press and the host sends no long-press event
        longClickListener = l;
    }
    private Handler uiHandler;

    public void setOnFocusChangeListener(OnFocusChangeListener l) {
        // stored, not called: the listener is kept and never called, because the host has no focus
        // model (no input connection, no key events) to report a focus change to Java
        focusChangeListener = l;
    }

    /**
     * Queues the runnable on the UI thread's message queue and returns. It does not run until the
     * host pumps the queue (Looper.dispatchDue), so a caller that posts from inside an executor or a
     * listener sees the runnable run after that code returns, as on Android. The framework holds a
     * post made before the view is attached until it is; here the queue takes it at once and the host
     * pumps it whenever it pumps, which is a simplification.
     */
    public boolean post(Runnable action) {
        return postDelayed(action, 0L);
    }

    public boolean postDelayed(Runnable action, long delayMillis) {
        if (uiHandler == null) {
            uiHandler = new Handler(Looper.getMainLooper());
        }
        return uiHandler.postDelayed(action, delayMillis);
    }

    /**
     * Removes every pending execution of the runnable from the UI thread's queue. The return value is
     * the documented one, which is NOT "it was queued": the Javadoc says it is true if the view could
     * ask the Handler to remove the runnable, and that the runnable may or may not have been in the
     * queue. Here the view always can, so it is always true; whether the runnable was removed is
     * visible in whether it later runs (tests/widget/WidgetTest.java). A null action is not described
     * by the documentation I read: it is treated as nothing to remove.
     */
    public boolean removeCallbacks(Runnable action) {
        if (action != null && uiHandler != null) {
            uiHandler.removeCallbacks(action);
        }
        return true;
    }

    /**
     * The observer of the whole tree this view is in: the framework shares one per window, so every
     * view walks to its root and returns that root's observer. Two views adding a global layout
     * listener therefore land in the same list (docs/DECISIONS.md entry 53).
     */
    public ViewTreeObserver getViewTreeObserver() {
        int root = handle;
        int p = ViewHost.parent(root);
        while (p >= 0) {
            root = p;
            p = ViewHost.parent(root);
        }
        return ViewTreeObserver.of(root);
    }

    /**
     * Delivers a key event the way the framework does: only the focused view receives it, and a down
     * or an up goes to `onKeyDown` or `onKeyUp`. Written from the public API documentation. This is
     * the view-level entry; the host calls it on the focused view because there is no window-level
     * dispatcher in this shim yet (docs/DECISIONS.md entry 58).
     */
    public boolean dispatchKeyEvent(KeyEvent event) {
        if (!isFocused()) {
            return false;
        }
        if (event.getAction() == KeyEvent.ACTION_DOWN) {
            return onKeyDown(event.getKeyCode(), event);
        }
        return onKeyUp(event.getKeyCode(), event);
    }

    public boolean onKeyDown(int keyCode, KeyEvent event) {
        return false;
    }

    public boolean onKeyUp(int keyCode, KeyEvent event) {
        return false;
    }

    public boolean isFocused() {
        return ViewHost.isFocused(handle);
    }

    public boolean requestFocus() {
        return ViewHost.requestFocus(handle);
    }

    /** AnyAndroid internal: the handle in the host's view tree. */
    public final int viewHandle() {
        return handle;
    }

    public ViewGroup.LayoutParams getLayoutParams() {
        return layoutParams;
    }

    public void setLayoutParams(ViewGroup.LayoutParams params) {
        layoutParams = params;
    }

    public int getId() {
        int id = ViewHost.idOf(handle);
        return id == 0 ? NO_ID : id;
    }

    public final int getLeft() {
        return ViewHost.left(handle);
    }

    public final int getTop() {
        return ViewHost.top(handle);
    }

    public final int getWidth() {
        return ViewHost.width(handle);
    }

    public final int getHeight() {
        return ViewHost.height(handle);
    }

    public final int getRight() {
        return getLeft() + getWidth();
    }

    public final int getBottom() {
        return getTop() + getHeight();
    }

    public ViewGroup getParent() {
        return (ViewGroup) ViewHost.wrap(ViewHost.parent(handle));
    }

    public boolean isEnabled() {
        return ViewHost.isEnabled(handle);
    }

    public boolean isClickable() {
        return clickable;
    }

    public void setClickable(boolean clickable) {
        this.clickable = clickable;
    }

    public boolean isPressed() {
        return pressed;
    }

    public void setOnClickListener(OnClickListener l) {
        clickable = true;
        clickListener = l;
    }

    public void setOnTouchListener(OnTouchListener l) {
        touchListener = l;
    }

    public boolean hasOnClickListeners() {
        return clickListener != null;
    }

    /** Calls the click listener, if any. Returns whether there was one. */
    public boolean performClick() {
        if (clickListener != null) {
            clickListener.onClick(this);
            return true;
        }
        return false;
    }

    public boolean dispatchTouchEvent(MotionEvent event) {
        if (touchListener != null && isEnabled() && touchListener.onTouch(this, event)) {
            return true;
        }
        return onTouchEvent(event);
    }

    /**
     * Press on DOWN, release inside the view on UP performs the click. Moving outside the view's
     * bounds cancels the press (Android also adds a touch slop; that is not modelled).
     */
    public boolean onTouchEvent(MotionEvent event) {
        if (!clickable) {
            return false;
        }
        if (!isEnabled()) {
            return true;
        }
        switch (event.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
                pressed = true;
                break;
            case MotionEvent.ACTION_MOVE:
                pressed = pressed && pointInside(event.getX(), event.getY());
                break;
            case MotionEvent.ACTION_UP:
                boolean was = pressed;
                pressed = false;
                if (was) {
                    performClick();
                }
                break;
            case MotionEvent.ACTION_CANCEL:
                pressed = false;
                break;
            default:
                break;
        }
        return true;
    }

    final boolean pointInside(float x, float y) {
        return x >= 0 && y >= 0 && x < getWidth() && y < getHeight();
    }
}
