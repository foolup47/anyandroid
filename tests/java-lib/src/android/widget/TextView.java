package android.widget;

import android.content.Context;
import android.content.res.Resources;
import android.graphics.Typeface;
import android.text.Editable;
import android.view.View;
import android.view.ViewHost;

/**
 * TextView: the text lives in the host's view tree and is drawn with Skia text layout. The
 * appearance setters keep their value on this object; which of them the paint path actually reads is
 * recorded per member, because a setter that remembers a value and changes nothing is the kind of
 * quiet gap the tracker exists for (docs/DECISIONS.md entry 33).
 */
public class TextView extends View {
    private int mInputType;
    private boolean mTextSelectable;
    private float mTextSize;
    private Typeface mTypeface;

    public TextView(int handle) {
        super(handle);
    }

    public TextView(Context context) {
        super(context);
    }

    public android.text.Layout getLayout() {
        throw new UnsupportedOperationException(
                "android.widget.TextView#getLayout is not implemented in AnyAndroid (the host keeps text layout in its view tree, not as a Layout object in Java)");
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
        writeText(text == null ? "" : text.toString());
    }

    /** AnyAndroid internal: the one place setText writes the node; EditText routes it through its watchers. */
    void writeText(String text) {
        ViewHost.setText(viewHandle(), text);
    }

    /**
     * The text of a string resource. The framework goes through the view's context and
     * Resources.getText; this goes through Resources.getString, which answers from the app's own
     * resource table through the host. A styled string would lose its spans, because
     * Resources.getText is not implemented here and compat/tracker.json lists it.
     */
    public void setText(int resid) {
        setText(new Resources().getString(resid));
    }

    /**
     * The input type as given. The framework's setInputType transforms it (a class and a variation
     * are added) and then calls this; there is no input connection here, so the value is stored as
     * given and nothing else reads it.
     */
    public void setRawInputType(int type) {
        // stored, not drawn: there is no input connection and no IME, so nothing consumes the type;
        // it is kept because the app sets it in onCreate and reads it back, and an echo of the value
        // that was set is better than a number invented here.
        mInputType = type;
    }

    public int getInputType() {
        return mInputType;
    }

    /**
     * Whether the text can be selected. Selection needs an input connection and a caret in the host
     * view tree, so no text can be selected; the flag is kept so a read back is the value that was
     * set rather than a guess.
     */
    public void setTextIsSelectable(boolean selectable) {
        // stored, not drawn: no caret exists in the host view tree, so nothing can be selected.
        mTextSelectable = selectable;
    }

    public boolean isTextSelectable() {
        return mTextSelectable;
    }

    /**
     * The text size in scaled pixels. The paint path takes its size from the layout's text node, so
     * the text keeps drawing at that size. getTextSize() is deliberately not declared: it returns
     * pixels, and the sp-to-px conversion needs display metrics this view does not hold, so it would
     * be a wrong number under a right name.
     */
    public void setTextSize(float size) {
        // stored, not drawn: the draw path reads the size from the layout, not from this field.
        mTextSize = size;
    }

    /** The typeface the app asked for. See android.graphics.Typeface for what is not drawn yet. */
    public void setTypeface(Typeface tf) {
        // stored, not drawn: the paint path has no family parameter (docs/DECISIONS.md entry 24).
        mTypeface = tf;
    }

    public Typeface getTypeface() {
        return mTypeface;
    }

    /**
     * The text as an Editable, or null when it is not one. A TextView's text is a plain string, so
     * this is null; an EditText overrides getText() to return the Editable and this returns it, which
     * is the framework's own rule.
     */
    public Editable getEditableText() {
        CharSequence text = getText();
        return text instanceof Editable ? (Editable) text : null;
    }
}
