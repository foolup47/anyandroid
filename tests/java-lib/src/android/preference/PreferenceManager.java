package android.preference;

import android.content.Context;
import android.content.SharedPreferences;

/**
 * Simplified PreferenceManager (written for AnyAndroid, not copied from AOSP). Only the default
 * preferences file is provided; preference screens and Preference objects are not implemented.
 */
public class PreferenceManager {
    public static final String KEY_HAS_SET_DEFAULT_VALUES = "_has_set_default_values";

    private final Context context;

    public PreferenceManager(Context context) {
        this.context = context;
    }

    public static SharedPreferences getDefaultSharedPreferences(Context context) {
        return context.getSharedPreferences(
                getDefaultSharedPreferencesName(context), Context.MODE_PRIVATE);
    }

    public static String getDefaultSharedPreferencesName(Context context) {
        return context.getPackageName() + "_preferences";
    }

    public Context getContext() {
        return context;
    }
}
