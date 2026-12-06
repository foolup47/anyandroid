package android.widget;

import android.content.Context;
import android.util.AttributeSet;

/**
 * Simplified EditText (written for AnyAndroid, not copied from AOSP): a TextView whose text the user
 * can edit. The text itself lives in the host's view tree, as TextView's does, so setText and getText
 * work; the hint, input type and ime options are kept as fields. Anything that needs an input
 * connection, a selection or the IME throws a named message and is listed in compat/tracker.json,
 * because a caret that does not exist cannot be moved.
 */
public class EditText extends TextView {
    private CharSequence mHint;
    private int mInputType;
    private int mImeOptions;
    private boolean mSingleLine;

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
        mInputType = type;
    }

    public int getInputType() {
        return mInputType;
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

    public void addTextChangedListener(android.text.TextWatcher watcher) {
        throw new UnsupportedOperationException(
                "android.widget.EditText#addTextChangedListener is not implemented in AnyAndroid (needs the editable text and its watchers)");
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
