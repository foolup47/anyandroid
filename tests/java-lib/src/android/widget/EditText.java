package android.widget;

import android.content.Context;
import android.text.Editable;
import android.util.AttributeSet;

/**
 * Simplified EditText (written for AnyAndroid, not copied from AOSP): a TextView whose text the user
 * can edit. The text itself lives in the host's view tree, as TextView's does, so setText and getText
 * work, and getText hands out an Editable that reads and writes that same node; the hint, input type
 * and ime options are kept as fields. Anything that needs an input connection, a selection or the IME
 * throws a named message and is listed in compat/tracker.json, because a caret that does not exist
 * cannot be moved.
 */
public class EditText extends TextView {
    private CharSequence mHint;
    private int mImeOptions;
    private boolean mSingleLine;
    private HostEditable mEditable;

    public EditText(Context context) {
        super(context);
    }

    public EditText(Context context, AttributeSet attrs) {
        super(context);
    }

    public EditText(Context context, AttributeSet attrs, int defStyleAttr) {
        super(context);
    }

    /**
     * AnyAndroid internal: an EditText wrapped around a node the host already inflated.
     * Package-private on purpose: the generated WidgetKinds in this package is the only caller, so
     * this class keeps no public member the framework does not have.
     */
    EditText(int handle) {
        super(handle);
    }

    /**
     * An EditText is its own node kind, not a TextView's: the host has to wrap an inflated node in
     * this class, because the app casts what findViewById returns. Inheriting TextView's kind here
     * was the bug that made every inflated EditText a TextView.
     */
    @Override
    protected int viewKind() {
        return WidgetKinds.KIND_EDIT_TEXT;
    }

    /**
     * The framework narrows TextView.getText() to Editable on EditText, and the dex resolves a member
     * by its exact descriptor: the editor's bytecode carries
     * {@code Landroid/widget/EditText;->getText()Landroid/text/Editable;}. Inheriting TextView's
     * CharSequence-returning method would leave that invoke unresolved, and the signature audit
     * cannot see it, because the audit compares the members a class declares and this one is
     * inherited (docs/DECISIONS.md entry 33). The widget fixture pins it instead: its line compiles
     * to that descriptor, so the test stops passing if this override goes away.
     *
     * The returned Editable is one object for the life of the view and reads and writes the host's
     * node, so it never holds a stale copy of the text.
     */
    /**
     * The length of the text in this view, as AOSP's EditText.length is: the same Editable getText
     * hands out, so it counts what the app would read. The editor calls it from wordCountText.
     */
    public int length() {
        return getText().length();
    }

    @Override
    public Editable getText() {
        if (mEditable == null) {
            mEditable = new HostEditable(viewHandle());
        }
        return mEditable;
    }

    /**
     * A typed character is appended to this view's own Editable, which is the path a device takes:
     * the edit goes through the text object, so the app's TextWatcher sees it. The key event here is
     * one the host synthesised from a single code point; it is not an IME and not a keyboard queue.
     * Returns false when the key produces no character, as the framework does for keys it does not
     * handle.
     */
    @Override
    public boolean onKeyDown(int keyCode, android.view.KeyEvent event) {
        int c = event.getUnicodeChar();
        if (c == 0) {
            return false;
        }
        Editable e = getText();
        if (e == null) {
            return false;
        }
        e.append(String.valueOf((char) c));
        return true;
    }

    public void setHint(CharSequence hint) {
        mHint = hint;
    }

    public void setHint(int resid) {
        mHint = null;
    }

    public CharSequence getHint() {
        return mHint;
    }

    public void setInputType(int type) {
        // The framework transforms the type (a class and a variation are added) and then stores it;
        // there is no input connection here, so the value is stored as given.
        setRawInputType(type);
    }

    public void setImeOptions(int imeOptions) {
        mImeOptions = imeOptions;
    }

    public int getImeOptions() {
        return mImeOptions;
    }

    public void setSingleLine() {
        mSingleLine = true;
    }

    public void setSingleLine(boolean singleLine) {
        mSingleLine = singleLine;
    }

    public void setSelection(int index) {
        throw new UnsupportedOperationException(
                "android.widget.EditText#setSelection is not implemented in AnyAndroid (needs an input connection and a caret in the host view tree)");
    }

    public void setSelection(int start, int stop) {
        throw new UnsupportedOperationException(
                "android.widget.EditText#setSelection is not implemented in AnyAndroid (needs an input connection and a caret in the host view tree)");
    }

    public int getSelectionStart() {
        throw new UnsupportedOperationException(
                "android.widget.EditText#getSelectionStart is not implemented in AnyAndroid (needs an input connection)");
    }

    public int getSelectionEnd() {
        throw new UnsupportedOperationException(
                "android.widget.EditText#getSelectionEnd is not implemented in AnyAndroid (needs an input connection)");
    }

    /**
     * The watcher is called around every change made through getText() and through setText: before,
     * on and after, in that order (HostEditable.replace). The order and the arguments are written from
     * the documentation; there is no device oracle.
     */
    public void addTextChangedListener(android.text.TextWatcher watcher) {
        ((HostEditable) getText()).addWatcher(watcher);
    }

    @Override
    void writeText(String text) {
        HostEditable e = (HostEditable) getText();
        e.replace(0, e.length(), text);
    }

    public void removeTextChangedListener(android.text.TextWatcher watcher) {
        throw new UnsupportedOperationException(
                "android.widget.EditText#removeTextChangedListener is not implemented in AnyAndroid (needs the editable text and its watchers)");
    }

    public void setError(CharSequence error) {
        throw new UnsupportedOperationException(
                "android.widget.EditText#setError is not implemented in AnyAndroid (needs a drawn error indicator)");
    }

    public void setFilters(android.text.InputFilter[] filters) {
        throw new UnsupportedOperationException(
                "android.widget.EditText#setFilters is not implemented in AnyAndroid (needs the editable text)");
    }

    public void setSelectAllOnFocus(boolean selectAllOnFocus) {
        throw new UnsupportedOperationException(
                "android.widget.EditText#setSelectAllOnFocus is not implemented in AnyAndroid (needs an input connection)");
    }
}
