package android.view;

import android.content.Context;
import android.util.AttributeSet;

/**
 * Simplified ViewGroup (written for AnyAndroid). Touch routing follows Android's documented
 * behaviour: on DOWN the children are tried from the last (topmost) to the first; the first one
 * that handles the event becomes the target for the rest of the gesture, which is sent to it with
 * coordinates translated to its own system. If no child handles it, the group's own
 * onTouchEvent gets it. Not modelled: onInterceptTouchEvent, multi-touch, scrolling offsets.
 */
public abstract class ViewGroup extends View {

    private View touchTarget;
    private boolean handlingSelf;

    protected ViewGroup(int handle) {
        super(handle);
    }

    protected ViewGroup(Context context, int kind) {
        super(context, kind);
    }

    public void addView(View child) {
        addView(child, -1);
    }

    public void addView(View child, int index) {
        ViewHost.addChild(handle, child.handle, index);
    }

    public void addView(View child, int width, int height) {
        LayoutParams lp = generateDefaultLayoutParams();
        lp.width = width;
        lp.height = height;
        child.setLayoutParams(lp);
        addView(child, -1);
    }

    public void addView(View child, LayoutParams params) {
        child.setLayoutParams(params);
        addView(child, -1);
    }

    public void addView(View child, int index, LayoutParams params) {
        child.setLayoutParams(params);
        addView(child, index);
    }

    public void removeView(View child) {
        if (!ViewHost.removeChild(handle, child.handle)) {
            throw new IllegalArgumentException("removeView: the view is not a child of this group");
        }
    }

    public void removeViewAt(int index) {
        if (!ViewHost.removeChildAt(handle, index)) {
            throw new IndexOutOfBoundsException("removeViewAt: no child at " + index);
        }
    }

    public void removeAllViews() {
        ViewHost.removeAllChildren(handle);
    }

    public int indexOfChild(View child) {
        for (int i = 0; i < getChildCount(); i++) {
            if (getChildAt(i) == child) return i;
        }
        return -1;
    }

    protected LayoutParams generateDefaultLayoutParams() {
        return new LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT);
    }

    public LayoutParams generateLayoutParams(AttributeSet attrs) {
        throw new UnsupportedOperationException(
                "android.view.ViewGroup#generateLayoutParams(AttributeSet) is not implemented in AnyAndroid (needs compiled layout attributes)");
    }

    /** A child's size request. Only the numbers are kept: no layout pass reads them yet. */
    public static class LayoutParams {
        public static final int FILL_PARENT = -1;
        public static final int MATCH_PARENT = -1;
        public static final int WRAP_CONTENT = -2;

        public int width;
        public int height;

        public LayoutParams(int width, int height) {
            this.width = width;
            this.height = height;
        }
    }

    public int getChildCount() {
        return ViewHost.childCount(handle);
    }

    public View getChildAt(int index) {
        return ViewHost.wrap(ViewHost.childAt(handle, index));
    }

    public boolean dispatchTouchEvent(MotionEvent e) {
        int action = e.getActionMasked();
        if (action == MotionEvent.ACTION_DOWN) {
            touchTarget = null;
            handlingSelf = false;
            for (int i = getChildCount() - 1; i >= 0; i--) {
                View child = getChildAt(i);
                if (!child.pointInside(e.getX() - child.getLeft(), e.getY() - child.getTop())) {
                    continue;
                }
                if (child.dispatchTouchEvent(translated(e, child))) {
                    touchTarget = child;
                    return true;
                }
            }
            handlingSelf = super.dispatchTouchEvent(e);
            return handlingSelf;
        }
        if (touchTarget != null) {
            View t = touchTarget;
            if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) {
                touchTarget = null;
            }
            return t.dispatchTouchEvent(translated(e, t));
        }
        if (handlingSelf) {
            if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) {
                handlingSelf = false;
            }
            return super.dispatchTouchEvent(e);
        }
        return false;
    }

    private static MotionEvent translated(MotionEvent e, View child) {
        MotionEvent c = MotionEvent.obtain(e);
        c.offsetLocation(-child.getLeft(), -child.getTop());
        return c;
    }
}
