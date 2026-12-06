package android.view;

import android.content.Context;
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

    private ViewTreeObserver viewTreeObserver;

    /** One observer per view here; the framework shares one per window. Nothing calls its listeners yet. */
    public ViewTreeObserver getViewTreeObserver() {
        if (viewTreeObserver == null) {
            viewTreeObserver = new ViewTreeObserver();
        }
        return viewTreeObserver;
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
