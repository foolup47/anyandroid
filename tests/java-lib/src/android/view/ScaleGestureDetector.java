package android.view;

import android.content.Context;

/**
 * Simplified ScaleGestureDetector (written for AnyAndroid from the public API documentation, no AOSP
 * source copied). A scale gesture needs two pointers and this build's MotionEvent carries one, so
 * onTouchEvent cannot detect anything and says so. getScaleFactor returns 1.0, which is what the
 * documented class returns before a gesture has started.
 */
public class ScaleGestureDetector {
    public interface OnScaleGestureListener {
        boolean onScale(ScaleGestureDetector detector);

        boolean onScaleBegin(ScaleGestureDetector detector);

        void onScaleEnd(ScaleGestureDetector detector);
    }

    /** Does nothing, as documented: onScale and onScaleBegin return false and onScaleEnd is empty. */
    public static class SimpleOnScaleGestureListener implements OnScaleGestureListener {
        public boolean onScale(ScaleGestureDetector detector) {
            return false;
        }

        public boolean onScaleBegin(ScaleGestureDetector detector) {
            return true;
        }

        public void onScaleEnd(ScaleGestureDetector detector) {
        }
    }

    private final OnScaleGestureListener listener;

    public ScaleGestureDetector(Context context, OnScaleGestureListener listener) {
        this.listener = listener;
    }

    public boolean onTouchEvent(MotionEvent event) {
        throw new UnsupportedOperationException(
                "android.view.ScaleGestureDetector#onTouchEvent is not implemented in AnyAndroid (a scale gesture needs two pointers and MotionEvent carries one)");
    }

    public float getScaleFactor() {
        return 1.0f;
    }
}
