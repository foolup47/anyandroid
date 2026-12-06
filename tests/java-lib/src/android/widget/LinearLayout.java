package android.widget;

import android.content.Context;
import android.view.ViewGroup;

/**
 * LinearLayout: the geometry is done by the host's view tree. A layout can be inflated or built in
 * code; a layout built in code is not laid out yet, so its children have zero bounds until the
 * layout stage is written.
 */
public class LinearLayout extends ViewGroup {
    public static final int HORIZONTAL = 0;
    public static final int VERTICAL = 1;

    public LinearLayout(int handle) {
        super(handle);
    }

    public LinearLayout(Context context) {
        super(context);
    }

    /** AnyAndroid internal: a LinearLayout is a layout node in the host's view tree. */
    protected int viewKind() {
        return WidgetKinds.KIND_LINEAR_LAYOUT;
    }
}
