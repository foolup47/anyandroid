package android.widget;

import android.content.Context;

/** Button: a clickable TextView. */
public class Button extends TextView {
    public Button(int handle) {
        super(handle);
        setClickable(true);
    }

    public Button(Context context) {
        super(context);
        setClickable(true);
    }

    /** AnyAndroid internal: a Button is a button node in the host's view tree. */
    protected int viewKind() {
        return WidgetKinds.KIND_BUTTON;
    }
}
