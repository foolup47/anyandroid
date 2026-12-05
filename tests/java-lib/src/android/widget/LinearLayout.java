package android.widget;

import android.content.Context;
import android.view.ViewGroup;

/** LinearLayout: the geometry is done by the host's view tree. Created by layout inflation only. */
public class LinearLayout extends ViewGroup {
    public static final int HORIZONTAL = 0;
    public static final int VERTICAL = 1;

    public LinearLayout(int handle) {
        super(handle);
    }

    public LinearLayout(Context context) {
        super(0);
        throw new UnsupportedOperationException("android.widget.LinearLayout#<init>(Context) is not implemented in AnyAndroid: create views by inflating a layout");
    }
}
