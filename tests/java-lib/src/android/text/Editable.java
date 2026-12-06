package android.text;

/**
 * Simplified Editable (written for AnyAndroid, not copied from AOSP): text a watcher or the app can
 * change in place. The framework's Editable is a Spannable over an in-memory buffer; here the text
 * lives in the host's view tree and the implementation is android.widget.HostEditable, so a write
 * through this interface is a write to the text the view draws. Spans are not implemented
 * (compat/tracker.json lists the span types), so this declares the text operations only.
 */
public interface Editable extends CharSequence {
    Editable replace(int st, int en, CharSequence text);

    Editable insert(int where, CharSequence text);

    Editable delete(int st, int en);

    void clear();

    Editable append(CharSequence text);
}
