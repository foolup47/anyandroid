import android.content.res.Resources;
import android.content.res.TypedArray;
import android.util.HostAttributeSet;

/**
 * The attribute priority order, one case per step, on a fixture whose five styles all set the same
 * attribute to a different value (crates/apk/tests/resprio). There is no oracle for this order: the
 * expected output in crates/vm/tests/theme.rs is written from the Android documentation for
 * Theme.obtainStyledAttributes(set, attrs, defStyleAttr, defStyleRes), not measured on a device.
 */
public class ThemeOrderTest {
    static final int TEXT_SIZE = 0x01010095;
    static final int MY_DEF_STYLE_ATTR = 0x7f010000;
    static final String PKG = "anyandroid.resprio";

    public static void main(String[] args) {
        Resources res = new Resources();
        int[] attrs = { TEXT_SIZE };
        int prio = res.getIdentifier("Prio", "style", PKG);
        int prioBase = res.getIdentifier("PrioBase", "style", PKG);
        int elem = res.getIdentifier("ElemStyle", "style", PKG);
        int defRes = res.getIdentifier("DefResStyle", "style", PKG);

        Resources.Theme theme = res.newTheme();
        theme.applyStyle(prio, true);

        // 1. the element's own value beats every style: 51sp
        print("xml", theme.obtainStyledAttributes(setWithTextSize(51), attrs, MY_DEF_STYLE_ATTR, defRes));
        // 2. the set's style attribute beats defStyleAttr, defStyleRes and the theme: 21sp
        print("style-attr", theme.obtainStyledAttributes(styleAttr(elem), attrs, MY_DEF_STYLE_ATTR, defRes));
        // 3. defStyleAttr beats defStyleRes and the theme: 31sp
        print("defstyle-attr", theme.obtainStyledAttributes(empty(), attrs, MY_DEF_STYLE_ATTR, defRes));
        // 4. defStyleRes beats the theme: 41sp
        print("defstyle-res", theme.obtainStyledAttributes(empty(), attrs, 0, defRes));
        // 5. the theme, nearest style first: Prio 12sp over its parent PrioBase 11sp
        print("theme", theme.obtainStyledAttributes(empty(), attrs, 0, 0));

        Resources.Theme parentOnly = res.newTheme();
        parentOnly.applyStyle(prioBase, true);
        print("theme-parent", parentOnly.obtainStyledAttributes(empty(), attrs, 0, 0));

        Resources.Theme none = res.newTheme();
        print("nothing", none.obtainStyledAttributes(empty(), attrs, 0, 0));
    }

    static HostAttributeSet empty() {
        return new HostAttributeSet(new int[0], new int[0], new int[0], new String[0],
                new String[0], "fixture", 0, 0, 0);
    }

    static HostAttributeSet styleAttr(int style) {
        return new HostAttributeSet(new int[0], new int[0], new int[0], new String[0],
                new String[0], "fixture", style, 0, 0);
    }

    /** An element that sets android:textSize itself, as a compiled dimension: radix 1/256, unit sp. */
    static HostAttributeSet setWithTextSize(int sp) {
        int data = (sp << 8) | 2;
        return new HostAttributeSet(new int[] { TEXT_SIZE }, new int[] { 5 }, new int[] { data },
                new String[] { null }, new String[] { "textSize" }, "fixture", 0, 0, 0);
    }

    static void print(String label, TypedArray a) {
        System.out.println(label + "=" + (int) a.getDimension(0, -1));
    }
}
