package android.widget;

import android.text.Editable;
import android.view.ViewHost;

/**
 * The Editable an EditText hands out, backed by the host's text node (written for AnyAndroid).
 *
 * Every read asks the host for the node's text and every write puts the new text back, so what a
 * listener or the app changes is what the view draws, an inflated EditText and one built in code
 * behave the same, and there is no second copy to keep in step. The framework's Editable is a
 * Spannable over a buffer of its own; spans are not implemented here, so this carries the text
 * operations only (compat/tracker.json lists the span types that still throw).
 *
 * Package-private on purpose: the framework has no class like this, and EditText.getText() is the
 * only thing that makes one, so nothing reaches the public surface (docs/DECISIONS.md entry 33).
 */
final class HostEditable implements Editable {
    private final int handle;

    HostEditable(int handle) {
        this.handle = handle;
    }

    private String text() {
        String s = ViewHost.getText(handle);
        return s == null ? "" : s;
    }

    public int length() {
        return text().length();
    }

    public char charAt(int index) {
        return text().charAt(index);
    }

    public CharSequence subSequence(int start, int end) {
        return text().subSequence(start, end);
    }

    /**
     * Replaces [st, en) with `text` on the host's node. The range is checked here rather than left to
     * String.substring, so a bad range throws the IndexOutOfBoundsException the framework's Editable
     * throws and says what the range was and how long the text is.
     */
    public Editable replace(int st, int en, CharSequence text) {
        String s = text();
        if (st < 0 || en > s.length() || st > en) {
            throw new IndexOutOfBoundsException(
                    "replace(" + st + ", " + en + ") on a text of length " + s.length());
        }
        String insert = text == null ? "" : text.toString();
        ViewHost.setText(handle, s.substring(0, st) + insert + s.substring(en));
        return this;
    }

    public Editable insert(int where, CharSequence text) {
        return replace(where, where, text);
    }

    public Editable delete(int st, int en) {
        return replace(st, en, "");
    }

    public void clear() {
        ViewHost.setText(handle, "");
    }

    public Editable append(CharSequence text) {
        return replace(length(), length(), text);
    }

    public String toString() {
        return text();
    }
}
