package android.os;

import java.util.HashMap;
import java.util.Set;

/** A typed key-value map. Written from the public API documentation (no Parcel support yet). */
public final class Bundle {
    private final HashMap<String, Object> map = new HashMap<String, Object>();

    public Bundle() {
    }

    public Bundle(Bundle other) {
        map.putAll(other.map);
    }

    public int size() {
        return map.size();
    }

    public boolean isEmpty() {
        return map.isEmpty();
    }

    public boolean containsKey(String key) {
        return map.containsKey(key);
    }

    public Set<String> keySet() {
        return map.keySet();
    }

    public void remove(String key) {
        map.remove(key);
    }

    public void clear() {
        map.clear();
    }

    public void putString(String key, String value) {
        map.put(key, value);
    }

    public void putInt(String key, int value) {
        map.put(key, Integer.valueOf(value));
    }

    public void putLong(String key, long value) {
        map.put(key, Long.valueOf(value));
    }

    public void putBoolean(String key, boolean value) {
        map.put(key, Boolean.valueOf(value));
    }

    public String getString(String key) {
        Object o = map.get(key);
        return o instanceof String ? (String) o : null;
    }

    /** The stored boolean, or false when the key is absent or holds something else. */
    public boolean getBoolean(String key) {
        return getBoolean(key, false);
    }

    public String getString(String key, String defaultValue) {
        String s = getString(key);
        return s == null ? defaultValue : s;
    }

    public int getInt(String key) {
        return getInt(key, 0);
    }

    public int getInt(String key, int defaultValue) {
        Object o = map.get(key);
        return o instanceof Integer ? ((Integer) o).intValue() : defaultValue;
    }

    /** The stored long, or 0 when the key is absent or holds something else. */
    public long getLong(String key) {
        return getLong(key, 0L);
    }

    public long getLong(String key, long defaultValue) {
        Object o = map.get(key);
        return o instanceof Long ? ((Long) o).longValue() : defaultValue;
    }

    public boolean getBoolean(String key, boolean defaultValue) {
        Object o = map.get(key);
        return o instanceof Boolean ? ((Boolean) o).booleanValue() : defaultValue;
    }

    public String toString() {
        return "Bundle[" + map + "]";
    }
}
