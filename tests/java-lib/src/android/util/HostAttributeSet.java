package android.util;

/**
 * The host's AttributeSet: the compiled attributes of one element, as the resource parser read them.
 * The inflater builds one per element and passes it to a view's constructor. Values are kept in the
 * resource table's own encoding (a Res_value type byte and data word), so nothing here has to guess
 * what a value meant; the string form is for the public getters only.
 */
public class HostAttributeSet implements AttributeSet {
    private final int[] ids;
    private final int[] types;
    private final int[] datas;
    private final String[] strings;
    private final String[] names;
    private final String position;
    private final int styleAttribute;
    private final int idAttribute;
    private final int classAttribute;

    public HostAttributeSet(int[] ids, int[] types, int[] datas, String[] strings, String[] names,
            String position, int styleAttribute, int idAttribute, int classAttribute) {
        this.ids = ids;
        this.types = types;
        this.datas = datas;
        this.strings = strings;
        this.names = names;
        this.position = position;
        this.styleAttribute = styleAttribute;
        this.idAttribute = idAttribute;
        this.classAttribute = classAttribute;
    }

    /** The Res_value type byte of the attribute at `index`, 0 when it carries none. */
    public int hostType(int index) {
        return index >= 0 && index < types.length ? types[index] : 0;
    }

    /** The Res_value data word of the attribute at `index`. */
    public int hostData(int index) {
        return index >= 0 && index < datas.length ? datas[index] : 0;
    }

    /** The text of a string attribute at `index`, or null. */
    public String hostString(int index) {
        return index >= 0 && index < strings.length ? strings[index] : null;
    }

    /** The resource id of the attribute at `index`, 0 when it has none. */
    public int hostId(int index) {
        return index >= 0 && index < ids.length ? ids[index] : 0;
    }

    public int getAttributeCount() {
        return ids.length;
    }

    public String getPositionDescription() {
        return position;
    }

    public String getAttributeName(int index) {
        return index >= 0 && index < names.length ? names[index] : null;
    }

    public String getAttributeValue(int index) {
        return hostString(index);
    }

    public String getAttributeValue(String namespace, String name) {
        int i = indexOf(name);
        return i < 0 ? null : hostString(i);
    }

    public int getAttributeResourceValue(String namespace, String name, int defaultValue) {
        int i = indexOf(name);
        return i < 0 || hostType(i) != android.content.res.TypedValue.TYPE_REFERENCE ? defaultValue : hostData(i);
    }

    public int getAttributeResourceValue(int index, int defaultValue) {
        return hostType(index) != android.content.res.TypedValue.TYPE_REFERENCE ? defaultValue : hostData(index);
    }

    public int getAttributeIntValue(String namespace, String name, int defaultValue) {
        return getAttributeIntValue(indexOf(name), defaultValue);
    }

    public int getAttributeIntValue(int index, int defaultValue) {
        int t = hostType(index);
        if (t >= android.content.res.TypedValue.TYPE_FIRST_INT && t <= android.content.res.TypedValue.TYPE_LAST_INT) {
            return hostData(index);
        }
        return defaultValue;
    }

    public boolean getAttributeBooleanValue(String namespace, String name, boolean defaultValue) {
        return getAttributeBooleanValue(indexOf(name), defaultValue);
    }

    public boolean getAttributeBooleanValue(int index, boolean defaultValue) {
        if (hostType(index) == android.content.res.TypedValue.TYPE_INT_BOOLEAN) {
            return hostData(index) != 0;
        }
        return defaultValue;
    }

    public float getAttributeFloatValue(String namespace, String name, float defaultValue) {
        return getAttributeFloatValue(indexOf(name), defaultValue);
    }

    public float getAttributeFloatValue(int index, float defaultValue) {
        if (hostType(index) == android.content.res.TypedValue.TYPE_FLOAT) {
            return Float.intBitsToFloat(hostData(index));
        }
        return defaultValue;
    }

    public int getAttributeListValue(String namespace, String attribute, String[] options, int defaultValue) {
        return getAttributeListValue(indexOf(attribute), options, defaultValue);
    }

    public int getAttributeListValue(int index, String[] options, int defaultValue) {
        String value = hostString(index);
        if (value == null || options == null) return defaultValue;
        for (int i = 0; i < options.length; i++) {
            if (options[i].equals(value)) return i;
        }
        return defaultValue;
    }

    public String getIdAttribute() {
        return idAttribute == 0 ? null : attributeName(idAttribute);
    }

    public String getClassAttribute() {
        return classAttribute == 0 ? null : attributeName(classAttribute);
    }

    public int getIdAttributeResourceValue(int defaultValue) {
        return idAttribute == 0 ? defaultValue : idAttribute;
    }

    public int getStyleAttribute() {
        return styleAttribute;
    }

    private int indexOf(String name) {
        if (name == null) return -1;
        for (int i = 0; i < names.length; i++) {
            if (name.equals(names[i])) return i;
        }
        return -1;
    }

    private String attributeName(int id) {
        for (int i = 0; i < ids.length; i++) {
            if (ids[i] == id) return names[i];
        }
        return null;
    }
}
