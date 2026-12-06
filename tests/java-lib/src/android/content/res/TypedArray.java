package android.content.res;

/**
 * Simplified TypedArray (written for AnyAndroid, not copied from AOSP): the values a theme resolved
 * for one array of attribute ids, in that order. Each slot keeps the table's own encoding, so the
 * getters convert rather than re-parse, and a slot that nothing set stays TYPE_NULL, which is what
 * hasValue reports.
 */
public class TypedArray {
    private final Resources mResources;
    private final DisplayMetrics mMetrics;
    private final int[] mTypes;
    private final int[] mDatas;
    private final String[] mStrings;
    private boolean mRecycled;

    TypedArray(Resources res, DisplayMetrics metrics, int[] types, int[] datas, String[] strings) {
        mResources = res;
        mMetrics = metrics;
        mTypes = types;
        mDatas = datas;
        mStrings = strings;
    }

    public int length() {
        return mTypes.length;
    }

    public int getIndexCount() {
        int n = 0;
        for (int i = 0; i < mTypes.length; i++) {
            if (mTypes[i] != TypedValue.TYPE_NULL) n++;
        }
        return n;
    }

    public int getIndex(int at) {
        int n = 0;
        for (int i = 0; i < mTypes.length; i++) {
            if (mTypes[i] != TypedValue.TYPE_NULL) {
                if (n == at) return i;
                n++;
            }
        }
        return -1;
    }

    public boolean hasValue(int index) {
        return mTypes[index] != TypedValue.TYPE_NULL;
    }

    public TypedValue peekValue(int index) {
        if (index < 0 || index >= mTypes.length || mTypes[index] == TypedValue.TYPE_NULL) return null;
        TypedValue v = new TypedValue();
        v.type = mTypes[index];
        v.data = mDatas[index];
        v.string = mStrings[index];
        return v;
    }

    public int getType(int index) {
        return mTypes[index];
    }

    public int getResourceId(int index, int defValue) {
        return mTypes[index] == TypedValue.TYPE_REFERENCE ? mDatas[index] : defValue;
    }

    public String getString(int index) {
        if (mStrings[index] != null) return mStrings[index];
        if (mTypes[index] == TypedValue.TYPE_REFERENCE) return mResources.getString(mDatas[index]);
        String coerced = TypedValue.coerceToString(mTypes[index], mDatas[index]);
        if (coerced == null) throw new Resources.NotFoundException("String resource ID #" + mDatas[index]);
        return coerced;
    }

    public CharSequence getText(int index) {
        return getString(index);
    }

    public String getNonResourceString(int index) {
        return mTypes[index] == TypedValue.TYPE_STRING ? mStrings[index] : null;
    }

    public int getInt(int index, int defValue) {
        int t = mTypes[index];
        if (t >= TypedValue.TYPE_FIRST_INT && t <= TypedValue.TYPE_LAST_INT) return mDatas[index];
        return defValue;
    }

    public int getInteger(int index, int defValue) {
        int t = mTypes[index];
        if (t == TypedValue.TYPE_INT_DEC || t == TypedValue.TYPE_INT_HEX) return mDatas[index];
        return defValue;
    }

    public float getFloat(int index, float defValue) {
        if (mTypes[index] == TypedValue.TYPE_FLOAT) return Float.intBitsToFloat(mDatas[index]);
        return defValue;
    }

    public boolean getBoolean(int index, boolean defValue) {
        if (mTypes[index] == TypedValue.TYPE_INT_BOOLEAN) return mDatas[index] != 0;
        return defValue;
    }

    public int getColor(int index, int defValue) {
        int t = mTypes[index];
        if (t >= TypedValue.TYPE_FIRST_COLOR_INT && t <= TypedValue.TYPE_LAST_COLOR_INT) return mDatas[index];
        if (t == TypedValue.TYPE_REFERENCE) return mResources.getColor(mDatas[index]);
        return defValue;
    }

    public float getDimension(int index, float defValue) {
        if (mTypes[index] == TypedValue.TYPE_DIMENSION) {
            return TypedValue.complexToDimension(mDatas[index], mMetrics);
        }
        return defValue;
    }

    public int getDimensionPixelSize(int index, int defValue) {
        if (mTypes[index] == TypedValue.TYPE_DIMENSION) {
            return TypedValue.complexToDimensionPixelSize(mDatas[index], mMetrics);
        }
        return defValue;
    }

    public int getDimensionPixelOffset(int index, int defValue) {
        if (mTypes[index] == TypedValue.TYPE_DIMENSION) {
            return TypedValue.complexToDimensionPixelOffset(mDatas[index], mMetrics);
        }
        return defValue;
    }

    public float getFraction(int index, int base, int pbase, float defValue) {
        if (mTypes[index] == TypedValue.TYPE_FRACTION) {
            return TypedValue.complexToFraction(mDatas[index], base, pbase);
        }
        return defValue;
    }

    public void recycle() {
        mRecycled = true;
    }

    public boolean isRecycled() {
        return mRecycled;
    }
}
