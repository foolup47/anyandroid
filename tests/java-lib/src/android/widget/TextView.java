package android.widget;

import android.content.Context;
import android.view.View;
import android.view.ViewHost;

/** TextView: the text lives in the host's view tree and is drawn with Skia text layout. */
public class TextView extends View {
    public TextView(int handle) {
        super(handle);
    }

    public TextView(Context context) {
        super(context);
    }

    /** AnyAndroid internal: a TextView is a text node in the host's view tree. */
    protected int viewKind() {
        return WidgetKinds.KIND_TEXT_VIEW;
    }

    public CharSequence getText() {
        String s = ViewHost.getText(viewHandle());
        return s == null ? "" : s;
    }

    public void setText(CharSequence text) {
        ViewHost.setText(viewHandle(), text == null ? "" : text.toString());
    }
}
