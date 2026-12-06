package android.widget;

import android.content.Context;
import android.view.View;
import android.view.ViewGroup;

/**
 * Simplified ScrollView (written for AnyAndroid, not copied from AOSP): a container with at most one
 * child, which is what a scrolling screen holds. The scroll offset is a field and nothing applies it:
 * scrolling needs a layout pass, a clip and an input connection in the host, so scrollTo, scrollBy,
 * smooth scrolling, fling and the overscroll members throw named messages and are listed in
 * compat/tracker.json. A child added to a ScrollView built in code has zero bounds and draws nothing,
 * because no layout pass reaches a container that is not in the drawn tree.
 */
public class ScrollView extends ViewGroup {
    private int scrollY;

    public ScrollView(int handle) {
        super(handle);
    }

    public ScrollView(Context context) {
        super(context);
    }

    /** AnyAndroid internal: a ScrollView is its own node kind in the host's view tree. */
    protected int viewKind() {
        return WidgetKinds.KIND_SCROLL_VIEW;
    }

    @Override
    public void addView(View child) {
        addView(child, -1);
    }

    @Override
    public void addView(View child, int index) {
        if (getChildCount() > 0) {
            throw new IllegalStateException("ScrollView can host only one direct child");
        }
        super.addView(child, index);
    }

    public int getScrollY() {
        return scrollY;
    }

    public int getMaxScrollAmount() {
        throw new UnsupportedOperationException(
                "android.widget.ScrollView#getMaxScrollAmount is not implemented in AnyAndroid (needs the measured content height)");
    }

    public void scrollTo(int x, int y) {
        throw new UnsupportedOperationException(
                "android.widget.ScrollView#scrollTo is not implemented in AnyAndroid (needs a layout pass and a clip in the host view tree)");
    }

    public void scrollBy(int x, int y) {
        throw new UnsupportedOperationException(
                "android.widget.ScrollView#scrollBy is not implemented in AnyAndroid (needs a layout pass and a clip in the host view tree)");
    }

    public void smoothScrollTo(int x, int y) {
        throw new UnsupportedOperationException(
                "android.widget.ScrollView#smoothScrollTo is not implemented in AnyAndroid (needs an animator and a frame loop)");
    }

    public void smoothScrollBy(int dx, int dy) {
        throw new UnsupportedOperationException(
                "android.widget.ScrollView#smoothScrollBy is not implemented in AnyAndroid (needs an animator and a frame loop)");
    }

    public void fling(int velocityY) {
        throw new UnsupportedOperationException(
                "android.widget.ScrollView#fling is not implemented in AnyAndroid (needs an animator and a frame loop)");
    }

    public void setFillViewport(boolean fillViewport) {
        throw new UnsupportedOperationException(
                "android.widget.ScrollView#setFillViewport is not implemented in AnyAndroid (needs the layout pass)");
    }
}
