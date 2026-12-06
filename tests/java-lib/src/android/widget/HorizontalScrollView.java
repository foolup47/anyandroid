package android.widget;

import android.content.Context;
import android.view.View;
import android.view.ViewGroup;

/**
 * Simplified HorizontalScrollView (written for AnyAndroid, not copied from AOSP): the sideways
 * version of ScrollView, one child, scrollX a field that nothing applies. Scrolling needs a layout
 * pass, a clip and an input connection in the host, so the scroll members throw named messages and
 * are listed in compat/tracker.json. A child added to one built in code has zero bounds and draws
 * nothing, because no layout pass reaches a container that is not in the drawn tree.
 */
public class HorizontalScrollView extends ViewGroup {
    private int scrollX;

    public HorizontalScrollView(int handle) {
        super(handle);
    }

    public HorizontalScrollView(Context context) {
        super(context);
    }

    /** AnyAndroid internal: a HorizontalScrollView is its own node kind in the host's view tree. */
    protected int viewKind() {
        return WidgetKinds.KIND_HORIZONTAL_SCROLL_VIEW;
    }

    @Override
    public void addView(View child) {
        addView(child, -1);
    }

    @Override
    public void addView(View child, int index) {
        if (getChildCount() > 0) {
            throw new IllegalStateException("HorizontalScrollView can host only one direct child");
        }
        super.addView(child, index);
    }

    public int getScrollX() {
        return scrollX;
    }

    public int getMaxScrollAmount() {
        throw new UnsupportedOperationException(
                "android.widget.HorizontalScrollView#getMaxScrollAmount is not implemented in AnyAndroid (needs the measured content width)");
    }

    public void scrollTo(int x, int y) {
        throw new UnsupportedOperationException(
                "android.widget.HorizontalScrollView#scrollTo is not implemented in AnyAndroid (needs a layout pass and a clip in the host view tree)");
    }

    public void scrollBy(int x, int y) {
        throw new UnsupportedOperationException(
                "android.widget.HorizontalScrollView#scrollBy is not implemented in AnyAndroid (needs a layout pass and a clip in the host view tree)");
    }

    public void smoothScrollTo(int x, int y) {
        throw new UnsupportedOperationException(
                "android.widget.HorizontalScrollView#smoothScrollTo is not implemented in AnyAndroid (needs an animator and a frame loop)");
    }

    public void smoothScrollBy(int dx, int dy) {
        throw new UnsupportedOperationException(
                "android.widget.HorizontalScrollView#smoothScrollBy is not implemented in AnyAndroid (needs an animator and a frame loop)");
    }

    public void fling(int velocityY) {
        throw new UnsupportedOperationException(
                "android.widget.HorizontalScrollView#fling is not implemented in AnyAndroid (needs an animator and a frame loop)");
    }

    public void setFillViewport(boolean fillViewport) {
        throw new UnsupportedOperationException(
                "android.widget.HorizontalScrollView#setFillViewport is not implemented in AnyAndroid (needs the layout pass)");
    }
}
