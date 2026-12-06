package android.text;

/** Simplified Editable (written for AnyAndroid, not copied from AOSP): text a watcher can change. */
public interface Editable extends CharSequence {
    Editable replace(int st, int en, CharSequence text);
}
