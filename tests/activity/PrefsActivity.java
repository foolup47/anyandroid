import android.app.Activity;
import android.content.Context;
import android.content.SharedPreferences;
import android.os.Bundle;
import android.preference.PreferenceManager;

/**
 * SharedPreferences through PreferenceManager and Context.getSharedPreferences, with change
 * listeners. There is no device or emulator oracle for this shim: the expected output is written
 * from the Android documentation (getDefaultSharedPreferences uses "<package>_preferences", an
 * editor stages changes until commit/apply, remove and clear apply at commit, listeners are called
 * once per changed key).
 */
public class PrefsActivity extends Activity {
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        SharedPreferences p = PreferenceManager.getDefaultSharedPreferences(this);
        System.out.println("default name = " + PreferenceManager.getDefaultSharedPreferencesName(this));
        System.out.println("missing = " + p.getString("missing", "fallback") + " " + p.getInt("missing", 42)
                + " " + p.getBoolean("missing", true));
        System.out.println("contains before = " + p.contains("font"));
        SharedPreferences.Editor e = p.edit();
        e.putInt("font", 18);
        e.putString("theme", "dark");
        e.putBoolean("wrap", true);
        System.out.println("staged not applied = " + p.contains("font"));
        System.out.println("commit = " + e.commit());
        System.out.println("after commit = " + p.getInt("font", 0) + " " + p.getString("theme", "")
                + " " + p.getBoolean("wrap", false));
        System.out.println("same instance = " + (PreferenceManager.getDefaultSharedPreferences(this) == p));

        SharedPreferences other = getSharedPreferences("other", Context.MODE_PRIVATE);
        System.out.println("other is separate = " + (other != p) + " " + other.contains("font"));
        SharedPreferences.Editor e2 = other.edit();
        e2.putLong("big", 1234567890123L);
        e2.putFloat("ratio", 1.5f);
        e2.apply();
        System.out.println("other values = " + other.getLong("big", 0) + " " + ((int) (other.getFloat("ratio", 0f) * 10f)));

        final int[] notes = new int[] {0};
        SharedPreferences.OnSharedPreferenceChangeListener listener =
                new SharedPreferences.OnSharedPreferenceChangeListener() {
                    public void onSharedPreferenceChanged(SharedPreferences prefs, String key) {
                        notes[0] = notes[0] + 1;
                        System.out.println("changed " + key);
                    }
                };
        p.registerOnSharedPreferenceChangeListener(listener);
        SharedPreferences.Editor e3 = p.edit();
        e3.putInt("font", 20);
        e3.commit();
        System.out.println("font now = " + p.getInt("font", 0) + " notifications = " + notes[0]);
        p.unregisterOnSharedPreferenceChangeListener(listener);
        SharedPreferences.Editor e4 = p.edit();
        e4.putInt("font", 22);
        e4.commit();
        System.out.println("after unregister = " + p.getInt("font", 0) + " notifications = " + notes[0]);

        SharedPreferences.Editor e5 = p.edit();
        e5.remove("theme");
        e5.commit();
        System.out.println("removed = " + p.contains("theme") + " " + p.getString("theme", "gone"));
        SharedPreferences.Editor e6 = p.edit();
        e6.clear();
        e6.commit();
        System.out.println("cleared = " + p.contains("font") + " " + p.getInt("font", -1));
    }
}
