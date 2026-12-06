package android.content;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Iterator;
import java.util.Map;
import java.util.Set;

/**
 * The SharedPreferences behind Context.getSharedPreferences (written for AnyAndroid, not copied
 * from AOSP). One instance per (app, name); edits are staged in the editor and applied on commit()
 * or apply(). In memory only: nothing is written to disk yet.
 */
public final class SharedPreferencesImpl implements SharedPreferences {
    private static final Object REMOVED = new Object();

    private final String name;
    private final HashMap<String, Object> values = new HashMap<String, Object>();
    private final ArrayList<OnSharedPreferenceChangeListener> listeners =
            new ArrayList<OnSharedPreferenceChangeListener>();

    public SharedPreferencesImpl(String name) {
        this.name = name;
    }

    public String getName() {
        return name;
    }

    public Map<String, ?> getAll() {
        HashMap<String, Object> copy = new HashMap<String, Object>();
        Iterator<Map.Entry<String, Object>> it = values.entrySet().iterator();
        while (it.hasNext()) {
            Map.Entry<String, Object> e = it.next();
            copy.put(e.getKey(), e.getValue());
        }
        return copy;
    }

    public String getString(String key, String defValue) {
        Object v = values.get(key);
        if (v == null) return defValue;
        return (String) v;
    }

    public Set<String> getStringSet(String key, Set<String> defValues) {
        Object v = values.get(key);
        if (v == null) return defValues;
        Set<String> copy = new HashSet<String>();
        Iterator<String> it = ((Set<String>) v).iterator();
        while (it.hasNext()) copy.add(it.next());
        return copy;
    }

    public int getInt(String key, int defValue) {
        Object v = values.get(key);
        if (v == null) return defValue;
        return ((Integer) v).intValue();
    }

    public long getLong(String key, long defValue) {
        Object v = values.get(key);
        if (v == null) return defValue;
        return ((Long) v).longValue();
    }

    public float getFloat(String key, float defValue) {
        Object v = values.get(key);
        if (v == null) return defValue;
        return ((float[]) v)[0];
    }

    public boolean getBoolean(String key, boolean defValue) {
        Object v = values.get(key);
        if (v == null) return defValue;
        return ((Boolean) v).booleanValue();
    }

    public boolean contains(String key) {
        return values.containsKey(key);
    }

    public Editor edit() {
        return new EditorImpl();
    }

    public void registerOnSharedPreferenceChangeListener(OnSharedPreferenceChangeListener listener) {
        if (listener == null) throw new NullPointerException("listener");
        if (!listeners.contains(listener)) listeners.add(listener);
    }

    public void unregisterOnSharedPreferenceChangeListener(OnSharedPreferenceChangeListener listener) {
        listeners.remove(listener);
    }

    private void notifyChanged(ArrayList<String> keys) {
        for (int i = 0; i < keys.size(); i = i + 1) {
            String key = keys.get(i);
            for (int j = 0; j < listeners.size(); j = j + 1) {
                listeners.get(j).onSharedPreferenceChanged(this, key);
            }
        }
    }

    private final class EditorImpl implements Editor {
        private final HashMap<String, Object> changes = new HashMap<String, Object>();
        private boolean clear;

        public Editor putString(String key, String value) {
            changes.put(key, value == null ? REMOVED : (Object) value);
            return this;
        }

        public Editor putStringSet(String key, Set<String> newValues) {
            changes.put(key, newValues == null ? REMOVED : (Object) newValues);
            return this;
        }

        public Editor putInt(String key, int value) {
            changes.put(key, Integer.valueOf(value));
            return this;
        }

        public Editor putLong(String key, long value) {
            changes.put(key, Long.valueOf(value));
            return this;
        }

        public Editor putFloat(String key, float value) {
            // A float is held in a one-element array: java.lang.Float does not exist in the VM yet,
            // so it cannot be boxed into the value map.
            changes.put(key, new float[] {value});
            return this;
        }

        public Editor putBoolean(String key, boolean value) {
            changes.put(key, Boolean.valueOf(value));
            return this;
        }

        public Editor remove(String key) {
            changes.put(key, REMOVED);
            return this;
        }

        public Editor clear() {
            clear = true;
            return this;
        }

        public boolean commit() {
            ArrayList<String> changed = new ArrayList<String>();
            if (clear) {
                Iterator<Map.Entry<String, Object>> it = values.entrySet().iterator();
                while (it.hasNext()) changed.add(it.next().getKey());
                values.clear();
            }
            Iterator<Map.Entry<String, Object>> it = changes.entrySet().iterator();
            while (it.hasNext()) {
                Map.Entry<String, Object> e = it.next();
                String key = e.getKey();
                Object value = e.getValue();
                if (value == REMOVED) values.remove(key);
                else values.put(key, value);
                if (!changed.contains(key)) changed.add(key);
            }
            changes.clear();
            clear = false;
            notifyChanged(changed);
            return true;
        }

        public void apply() {
            commit();
        }
    }
}
