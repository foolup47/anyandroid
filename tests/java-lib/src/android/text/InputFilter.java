package android.text;

/** Simplified InputFilter (written for AnyAndroid, not copied from AOSP): the documented method. */
public interface InputFilter {
    CharSequence filter(CharSequence source, int start, int end, Spanned dest, int dstart, int dend);
}
