package android.widget;

import android.content.Context;

/** Button: a clickable TextView. */
public class Button extends TextView {
    public Button(int handle) {
        super(handle);
        setClickable(true);
    }

    public Button(Context context) {
        super(context, 3);
        setClickable(true);
    }
}
