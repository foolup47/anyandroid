package android.text;

/**
 * Simplified TextWatcher (written for AnyAndroid, not copied from AOSP): the documented callbacks an
 * editable text notifies. Nothing calls them yet, because the editable text and its watchers are not
 * implemented; EditText#addTextChangedListener says so with a named message.
 */
public interface TextWatcher {
    void beforeTextChanged(CharSequence s, int start, int count, int after);

    void onTextChanged(CharSequence s, int start, int before, int count);

    void afterTextChanged(Editable s);
}
