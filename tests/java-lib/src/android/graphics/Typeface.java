package android.graphics;

/**
 * Simplified Typeface (written for AnyAndroid, not copied from AOSP): a family name and a style,
 * kept as a value.
 *
 * It is a value type because that is all the app needs from it: the editor picks a family from its
 * own resources and asks for a monospace one, and every call it makes has to return something it can
 * pass on and compare. Nothing draws with the family yet. The paint path takes a size, a colour and a
 * width and has no family parameter (docs/DECISIONS.md entry 24), so a TextView given one of these
 * stores it and keeps drawing at the layout's own typeface, and compat/tracker.json lists the setters
 * as stored, not drawn.
 */
public final class Typeface {
    public static final int NORMAL = 0;
    public static final int BOLD = 1;
    public static final int ITALIC = 2;
    public static final int BOLD_ITALIC = 3;

    public static final Typeface DEFAULT = new Typeface(null, NORMAL);
    public static final Typeface DEFAULT_BOLD = new Typeface(null, BOLD);
    public static final Typeface SANS_SERIF = new Typeface("sans-serif", NORMAL);
    public static final Typeface SERIF = new Typeface("serif", NORMAL);
    public static final Typeface MONOSPACE = new Typeface("monospace", NORMAL);

    /** The family this typeface was asked for, or null for the platform's default family. */
    private final String mFamily;
    private final int mStyle;

    private Typeface(String family, int style) {
        mFamily = family;
        mStyle = style;
    }

    /**
     * A typeface for a family name and a style. A known family at NORMAL hands back that family's own
     * object (MONOSPACE for "monospace"), so an app that compares identity gets the answer a device
     * gives it. An unknown name is kept as given rather than mapped onto another family: a silent
     * substitution would draw something plausible under a name that says otherwise.
     */
    public static Typeface create(String familyName, int style) {
        if (familyName == null) return defaultFromStyle(style);
        if (familyName.equals("sans-serif")) return create(SANS_SERIF, style);
        if (familyName.equals("serif")) return create(SERIF, style);
        if (familyName.equals("monospace")) return create(MONOSPACE, style);
        return new Typeface(familyName, style & BOLD_ITALIC);
    }

    /** The same family in another style, and the same object when the style does not change. */
    public static Typeface create(Typeface family, int style) {
        if (family == null) return defaultFromStyle(style);
        style &= BOLD_ITALIC;
        if (family.mStyle == style) return family;
        return new Typeface(family.mFamily, style);
    }

    /** The default family in one of the four styles. */
    public static Typeface defaultFromStyle(int style) {
        switch (style & BOLD_ITALIC) {
            case BOLD:
                return DEFAULT_BOLD;
            case ITALIC:
            case BOLD_ITALIC:
                return new Typeface(null, style & BOLD_ITALIC);
            default:
                return DEFAULT;
        }
    }

    public int getStyle() {
        return mStyle;
    }

    public final boolean isBold() {
        return (mStyle & BOLD) != 0;
    }

    public final boolean isItalic() {
        return (mStyle & ITALIC) != 0;
    }
}
