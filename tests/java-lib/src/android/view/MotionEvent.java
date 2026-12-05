package android.view;

/**
 * Simplified MotionEvent (written for AnyAndroid): one pointer, no history, no axes beyond x and
 * y. A mouse press, move with the left button down, and release map to DOWN, MOVE, UP.
 * Coordinates are in the coordinate system of the view that receives the event, in pixels.
 */
public final class MotionEvent {
    public static final int ACTION_DOWN = 0;
    public static final int ACTION_UP = 1;
    public static final int ACTION_MOVE = 2;
    public static final int ACTION_CANCEL = 3;
    public static final int ACTION_MASK = 0xff;

    private int action;
    private float x;
    private float y;
    private long downTime;
    private long eventTime;

    private MotionEvent() {
    }

    public static MotionEvent obtain(long downTime, long eventTime, int action, float x, float y, int metaState) {
        MotionEvent e = new MotionEvent();
        e.downTime = downTime;
        e.eventTime = eventTime;
        e.action = action;
        e.x = x;
        e.y = y;
        return e;
    }

    public static MotionEvent obtain(MotionEvent o) {
        return obtain(o.downTime, o.eventTime, o.action, o.x, o.y, 0);
    }

    public final int getAction() {
        return action;
    }

    public final int getActionMasked() {
        return action & ACTION_MASK;
    }

    public final float getX() {
        return x;
    }

    public final float getY() {
        return y;
    }

    public final int getPointerCount() {
        return 1;
    }

    public final long getDownTime() {
        return downTime;
    }

    public final long getEventTime() {
        return eventTime;
    }

    public final void offsetLocation(float dx, float dy) {
        x += dx;
        y += dy;
    }

    public final void setAction(int action) {
        this.action = action;
    }

    public final void recycle() {
    }
}
