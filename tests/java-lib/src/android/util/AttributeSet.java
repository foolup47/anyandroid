package android.util;

/**
 * Simplified AttributeSet (written for AnyAndroid, not copied from AOSP): the compiled attributes of
 * one XML element, as the inflater hands them to a view's constructor. The methods are the documented
 * public ones; the raw typed values come from {@link HostAttributeSet}, which is ours.
 */
public interface AttributeSet {
    int getAttributeCount();

    String getPositionDescription();

    String getAttributeName(int index);

    String getAttributeValue(int index);

    String getAttributeValue(String namespace, String name);

    int getAttributeResourceValue(String namespace, String name, int defaultValue);

    int getAttributeResourceValue(int index, int defaultValue);

    int getAttributeIntValue(String namespace, String name, int defaultValue);

    int getAttributeIntValue(int index, int defaultValue);

    boolean getAttributeBooleanValue(String namespace, String name, boolean defaultValue);

    boolean getAttributeBooleanValue(int index, boolean defaultValue);

    float getAttributeFloatValue(String namespace, String name, float defaultValue);

    float getAttributeFloatValue(int index, float defaultValue);

    int getAttributeListValue(String namespace, String attribute, String[] options, int defaultValue);

    int getAttributeListValue(int index, String[] options, int defaultValue);

    String getIdAttribute();

    String getClassAttribute();

    int getIdAttributeResourceValue(int defaultValue);

    int getStyleAttribute();
}
