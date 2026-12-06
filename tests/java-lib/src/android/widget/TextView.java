package android.widget;

import android.content.Context;
import android.view.View;
import android.view.ViewHost;

/** TextView: the text lives in the host's view tree and is drawn with Skia text layout. */
public class TextView extends View {
    public TextView(int handle) {
        super(handle);
    }

    /** AnyAndroid internal: the node's kind in the host's view tree. */
    protected TextView(Context context, int kind) {
        super(context, kind);
    }

    public TextView(Context context) {
        this(context, 2);
    }

    public CharSequence getText() {
        String s = ViewHost.getText(viewHandle());
        return s == null ? "" : s;
    }

    public void setText(CharSequence text) {
        ViewHost.setText(viewHandle(), text == null ? "" : text.toString());
    }
}
