package android.widget;

import android.text.Editable;
import android.text.TextWatcher;
import android.view.ViewHost;
import java.util.ArrayList;
import java.util.List;

/**
 * The Editable an EditText hands out, backed by the host's text node (written for AnyAndroid).
 *
 * Every read asks the host for the node's text and every write puts the new text back, so what a
 * listener or the app changes is what the view draws, an inflated EditText and one built in code
 * behave the same, and there is no second copy to keep in step. The framework's Editable is a
 * Spannable over a buffer of its own; spans are not implemented here, so this carries the text
 * operations only (compat/tracker.json lists the span types that still throw).
 *
 * Watchers added with EditText.addTextChangedListener are called for every change made through this
 * object and through EditText.setText. A change the host makes by itself (typing, once there is an
 * input connection) does not reach them, because nothing reports it to Java yet.
 *
 * Package-private on purpose: the framework has no class like this, and EditText.getText() is the
 * only thing that makes one, so nothing reaches the public surface (docs/DECISIONS.md entry 33).
 */
final class HostEditable implements Editable {
    private final int handle;
    private final List<TextWatcher> watchers = new ArrayList<TextWatcher>();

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

    void addWatcher(TextWatcher watcher) {
        if (watcher == null) {
            throw new NullPointerException("watcher == null");
        }
        watchers.add(watcher);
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
        int removed = en - st;
        // The documented order: every watcher's beforeTextChanged (the text is still the old one),
        // then the write, then every watcher's onTextChanged, then every afterTextChanged. A watcher
        // added or removed while this runs does not change who is called for this edit.
        TextWatcher[] w = watchers.toArray(new TextWatcher[0]);
        for (int i = 0; i < w.length; i++) {
            w[i].beforeTextChanged(this, st, removed, insert.length());
        }
        ViewHost.setText(handle, s.substring(0, st) + insert + s.substring(en));
        for (int i = 0; i < w.length; i++) {
            w[i].onTextChanged(this, st, removed, insert.length());
        }
        for (int i = 0; i < w.length; i++) {
            w[i].afterTextChanged(this);
        }
        return this;
    }

    public Editable insert(int where, CharSequence text) {
        return replace(where, where, text);
    }

    public Editable delete(int st, int en) {
        return replace(st, en, "");
    }

    public void clear() {
        replace(0, length(), "");
    }

    public Editable append(CharSequence text) {
        return replace(length(), length(), text);
    }

    public String toString() {
        return text();
    }
}
