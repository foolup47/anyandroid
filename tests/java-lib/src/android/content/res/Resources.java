package android.content.res;

import android.util.AttributeSet;
import android.util.HostAttributeSet;

/**
 * Simplified Resources (written for AnyAndroid, not copied from AOSP): the configuration and display
 * metrics an app reads on its way up, plus the theme stack and attribute resolution. Strings and
 * string arrays come from the app's own table through the host; anything else still throws a named
 * exception, so an app that needs it fails loudly and compat/tracker.json lists it.
 */
public class Resources {
    private final Configuration configuration = new Configuration();
    private final DisplayMetrics metrics = new DisplayMetrics();

    public Resources() {
    }

    public Configuration getConfiguration() {
        return configuration;
    }

    public DisplayMetrics getDisplayMetrics() {
        return metrics;
    }

    public String getString(int id) {
        String s = hostString(id);
        if (s == null) throw new NotFoundException("String resource ID #" + id);
        return s;
    }

    public String[] getStringArray(int id) {
        String[] a = hostStringArray(id);
        if (a == null) throw new NotFoundException("String array resource ID #" + id);
        return a;
    }

    public CharSequence getText(int id) {
        throw new UnsupportedOperationException("android.content.res.Resources#getText(" + id + ") is not implemented in AnyAndroid (needs the resource table in the Java shim)");
    }

    public Object getDrawable(int id) {
        throw new UnsupportedOperationException("android.content.res.Resources#getDrawable(" + id + ") is not implemented in AnyAndroid");
    }

    public int getColor(int id) {
        throw new UnsupportedOperationException("android.content.res.Resources#getColor(" + id + ") is not implemented in AnyAndroid");
    }

    public int getIdentifier(String name, String defType, String defPackage) {
        return hostIdentifier(name, defType, defPackage);
    }

    public float getDimension(int id) {
        throw new UnsupportedOperationException("android.content.res.Resources#getDimension(" + id + ") is not implemented in AnyAndroid");
    }

    public int getDimensionPixelSize(int id) {
        throw new UnsupportedOperationException("android.content.res.Resources#getDimensionPixelSize(" + id + ") is not implemented in AnyAndroid");
    }

    /** A fresh, empty theme. The caller applies styles to it with {@link Theme#applyStyle}. */
    public Theme newTheme() {
        return new Theme(this);
    }

    /**
     * The theme stack and attribute resolution.
     *
     * The order in {@link #obtainStyledAttributes(AttributeSet, int[], int, int)} is the one the
     * Android documentation gives for that method, and there is no oracle for it (aapt2 resolves
     * resources, not priorities), so the tests that pin it are written from the documentation:
     *
     * 1. the attribute set's own value,
     * 2. the style named by the set's {@code style} attribute,
     * 3. the style named by {@code defStyleAttr},
     * 4. the {@code defStyleRes} style,
     * 5. the theme's own value.
     *
     * Within one step a style's parents are searched before the next step starts, nearest style
     * first. A step whose style is not in the app's table (a framework style) is reported as not
     * established rather than skipped, because falling through to a lower-priority value would look
     * like a resolution.
     *
     * The order between several styles applied to one theme is not documented; this takes the most
     * recently applied one first, and docs/DECISIONS.md records that choice.
     */
    public static final class Theme {
        private final Resources mResources;
        private int[] mStyles = new int[4];
        private int mStyleCount;

        Theme(Resources res) {
            mResources = res;
        }

        public Resources getResources() {
            return mResources;
        }

        /** Adds a style to this theme's stack. A style already applied is not added again. */
        public void applyStyle(int resid, boolean force) {
            if (resid == 0) return;
            for (int i = 0; i < mStyleCount; i++) {
                if (mStyles[i] == resid) return;
            }
            if (mStyleCount == mStyles.length) {
                int[] grown = new int[mStyleCount * 2];
                System.arraycopy(mStyles, 0, grown, 0, mStyleCount);
                mStyles = grown;
            }
            mStyles[mStyleCount++] = resid;
        }

        public void setTo(Theme other) {
            mStyleCount = 0;
            for (int i = 0; i < other.mStyleCount; i++) applyStyle(other.mStyles[i], true);
        }

        public int[] getAppliedStyles() {
            int[] out = new int[mStyleCount];
            System.arraycopy(mStyles, 0, out, 0, mStyleCount);
            return out;
        }

        /**
         * The value this theme gives `resid`, from its own styles and their parents. With
         * `resolveRefs` a reference is followed to its value, which needs the `?attr` second pass
         * (item 4) and therefore throws until that exists.
         */
        public boolean resolveAttribute(int resid, TypedValue outValue, boolean resolveRefs) {
            if (!resolvePlain(resid, outValue)) {
                outValue.type = TypedValue.TYPE_NULL;
                outValue.data = 0;
                outValue.string = null;
                return false;
            }
            if (resolveRefs) dereference(outValue, new int[8], 0);
            return true;
        }

        /** The value the theme's own styles give an attribute, without following anything. */
        private boolean resolvePlain(int attr, TypedValue out) {
            for (int i = mStyleCount - 1; i >= 0; i--) {
                if (resolveInChain(mStyles[i], attr, out)) return true;
            }
            return false;
        }

        /**
         * The second pass: an `?attr` value is looked up again in the theme, following a chain of
         * them until a value that is not an attribute is reached. A cycle, or a chain longer than
         * the guard, throws: a theme that points at itself has no value to give, and returning the
         * reference would look like a resolution.
         */
        private void dereference(TypedValue v, int[] seen, int depth) {
            int steps = 0;
            while (v.type == TypedValue.TYPE_ATTRIBUTE) {
                if (depth >= seen.length || steps++ >= seen.length) {
                    throw new IllegalStateException(
                            "?attr chain is longer than " + seen.length + " steps in this theme, stopped");
                }
                int attr = v.data;
                for (int i = 0; i < depth; i++) {
                    if (seen[i] == attr) {
                        throw new IllegalStateException(
                                "?attr chain loops back on 0x" + Integer.toHexString(attr) + ", stopped");
                    }
                }
                seen[depth] = attr;
                depth++;
                if (!resolvePlain(attr, v)) {
                    throw new IllegalStateException(
                            "?attr/0x" + Integer.toHexString(attr) + " is not set in this theme");
                }
            }
        }

        public TypedArray obtainStyledAttributes(int[] attrs) {
            return obtainStyledAttributes(null, attrs, 0, 0);
        }

        public TypedArray obtainStyledAttributes(int resid, int[] attrs) {
            int[] styles = new int[1 + mStyleCount];
            int n = 0;
            if (resid != 0) styles[n++] = resid;
            for (int i = 0; i < mStyleCount; i++) styles[n++] = mStyles[i];
            return resolve(attrs, styles, n, null);
        }

        public TypedArray obtainStyledAttributes(AttributeSet set, int[] attrs, int defStyleAttr,
                int defStyleRes) {
            int[] styles = new int[4 + mStyleCount];
            int n = 0;
            if (set != null) {
                int styleAttribute = set.getStyleAttribute();
                if (styleAttribute != 0) styles[n++] = styleAttribute;
            }
            if (defStyleAttr != 0) {
                TypedValue v = new TypedValue();
                // A defStyle attribute's value is itself a reference to a style, so it is read
                // without following it.
                if (resolveAttribute(defStyleAttr, v, false) && v.type == TypedValue.TYPE_REFERENCE) {
                    styles[n++] = v.data;
                }
            }
            if (defStyleRes != 0) styles[n++] = defStyleRes;
            for (int i = 0; i < mStyleCount; i++) styles[n++] = mStyles[i];
            return resolve(attrs, styles, n, set);
        }

        private TypedArray resolve(int[] attrs, int[] styles, int styleCount, AttributeSet set) {
            int n = attrs.length;
            int[] types = new int[n];
            int[] datas = new int[n];
            String[] strings = new String[n];
            for (int i = 0; i < n; i++) {
                int attr = attrs[i];
                // Step 1: the element's own attribute.
                if (set instanceof HostAttributeSet) {
                    HostAttributeSet host = (HostAttributeSet) set;
                    int index = indexOf(host, attr);
                    if (index >= 0) {
                        int type = host.hostType(index);
                        if (type != TypedValue.TYPE_NULL) {
                            types[i] = type;
                            datas[i] = host.hostData(index);
                            strings[i] = host.hostString(index);
                            continue;
                        }
                    }
                }
                // Steps 2 to 5: the candidate styles in priority order, each with its parents.
                TypedValue out = new TypedValue();
                boolean found = false;
                for (int s = 0; s < styleCount; s++) {
                    if (resolveInChain(styles[s], attr, out)) {
                        found = true;
                        break;
                    }
                }
                if (!found) continue;
                // An ?attr value is followed in the theme, which is the second pass.
                if (out.type == TypedValue.TYPE_ATTRIBUTE) dereference(out, new int[8], 0);
                types[i] = out.type;
                datas[i] = out.data;
                strings[i] = out.string == null ? null : out.string.toString();
            }
            return new TypedArray(mResources, mResources.metrics, types, datas, strings);
        }

        private static int indexOf(HostAttributeSet set, int attr) {
            for (int i = 0; i < set.getAttributeCount(); i++) {
                if (set.hostId(i) == attr) return i;
            }
            return -1;
        }

        /** The value one style chain gives an attribute: nearest style first, then its parents. */
        private static boolean resolveInChain(int style, int attr, TypedValue out) {
            int cur = style;
            for (int guard = 0; cur != 0 && guard < 32; guard++) {
                int type = hostStyleType(cur, attr);
                if (type != TypedValue.TYPE_NULL) {
                    out.type = type;
                    out.data = hostStyleData(cur, attr);
                    out.string = type == TypedValue.TYPE_STRING ? hostStyleString(cur, attr) : null;
                    return true;
                }
                cur = hostStyleParent(cur);
            }
            return false;
        }
    }

    // The host's resource table. Each returns null (or -1) when the id is not that kind of value,
    // which the methods above turn into a NotFoundException, as Android does.

    private static native String hostString(int id);

    private static native String[] hostStringArray(int id);

    private static native int hostIdentifier(String name, String defType, String defPackage);

    // Style lookups for the theme stack: the host owns the table, the shim owns the order.

    private static native int hostStyleParent(int style);

    private static native int hostStyleType(int style, int attr);

    private static native int hostStyleData(int style, int attr);

    private static native String hostStyleString(int style, int attr);

    public static class NotFoundException extends RuntimeException {
        public NotFoundException(String name) {
            super(name);
        }
    }
}
