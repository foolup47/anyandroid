package android.view;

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
