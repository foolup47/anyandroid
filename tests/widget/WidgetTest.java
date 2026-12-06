import android.content.Context;
import android.graphics.Typeface;
import android.os.Looper;
import android.text.Editable;
import android.text.style.BackgroundColorSpan;
import android.view.MotionEvent;
import android.view.ScaleGestureDetector;
import android.view.ViewTreeObserver;
import android.view.HostMenu;
import android.view.Menu;
import android.view.MenuItem;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.HorizontalScrollView;
import android.widget.ScrollView;

/**
 * The widget classes that exist as plain data: menus add, find and remove without a host seam, and
 * EditText keeps its hint and input type. Everything that needs a window or an input connection must
 * throw its named message rather than do nothing, and the expected output in
 * crates/vm/tests/widget.rs is written from what those classes document, not from a device.
 */
public class WidgetTest {
    /** The smallest context that can be handed to a view constructor: nothing here reads it. */
    static final class Ctx extends Context {
        public String getPackageName() {
            return "org.test.widget";
        }

        public Looper getMainLooper() {
            return null;
        }
    }

    public static void main(String[] args) {
        HostMenu menu = new HostMenu();
        MenuItem open = menu.add(Menu.NONE, 100, 0, "Open");
        menu.add(Menu.NONE, 200, 1, "Save");
        menu.addSubMenu(Menu.NONE, 300, 2, "More").add(Menu.NONE, 301, 0, "About");

        System.out.println("menu-size=" + menu.size());
        System.out.println("menu-sub-item=" + menu.findItem(301).getTitle());
        System.out.println("menu-missing=" + menu.findItem(999));
        open.setEnabled(false);
        System.out.println("menu-disabled=" + open.isEnabled());
        menu.removeItem(200);
        System.out.println("menu-after-remove=" + menu.size() + "," + menu.findItem(200));
        try {
            menu.performIdentifierAction(100, 0);
            System.out.println("menu-dispatch=no exception");
        } catch (UnsupportedOperationException e) {
            System.out.println("menu-dispatch=UnsupportedOperationException");
        }

        Ctx ctx = new Ctx();
        EditText field = new EditText(ctx);
        field.setHint("name");
        field.setInputType(1);
        field.setSingleLine(true);
        System.out.println("edittext-handle-set=" + (field.viewHandle() >= 0));
        System.out.println("edittext-hint=" + field.getHint());
        System.out.println("edittext-inputtype=" + field.getInputType());
        field.setText("hello");
        System.out.println("edittext-text=" + field.getText());
        System.out.println("edittext-id=" + field.getId());
        System.out.println("edittext-parent=" + field.getParent());
        System.out.println("edittext-width=" + field.getWidth());
        EditText other = new EditText(ctx);
        other.setText("second");
        System.out.println("edittext-independent=" + other.getText() + "," + field.getText());
        LinearLayout box = new LinearLayout(ctx);
        box.addView(field);
        box.addView(other, 0);
        System.out.println("group-count=" + box.getChildCount());
        System.out.println("group-first=" + (box.getChildAt(0) == other));
        System.out.println("group-index=" + box.indexOfChild(field));
        box.removeView(other);
        System.out.println("group-after-remove=" + box.getChildCount() + "," + box.indexOfChild(other));
        box.removeAllViews();
        System.out.println("group-after-clear=" + box.getChildCount());
        System.out.println("group-child-width=" + field.getWidth());
        try {
            box.addView(box);
            System.out.println("group-cycle=no exception");
        } catch (IllegalArgumentException e) {
            System.out.println("group-cycle=IllegalArgumentException");
        }
        ScrollView scroller = new ScrollView(ctx);
        scroller.addView(field);
        System.out.println("scroll-count=" + scroller.getChildCount());
        System.out.println("scroll-y=" + scroller.getScrollY());
        try {
            scroller.addView(other);
            System.out.println("scroll-second=no exception");
        } catch (IllegalStateException e) {
            System.out.println("scroll-second=IllegalStateException");
        }
        try {
            scroller.scrollTo(0, 10);
            System.out.println("scroll-to=no exception");
        } catch (UnsupportedOperationException e) {
            System.out.println("scroll-to=UnsupportedOperationException");
        }
        HorizontalScrollView sideways = new HorizontalScrollView(ctx);
        sideways.addView(other);
        System.out.println("hscroll-count=" + sideways.getChildCount());
        System.out.println("hscroll-x=" + sideways.getScrollX());
        try {
            sideways.scrollBy(5, 0);
            System.out.println("hscroll-by=no exception");
        } catch (UnsupportedOperationException e) {
            System.out.println("hscroll-by=UnsupportedOperationException");
        }
        try {
            field.setSelection(0);
            System.out.println("edittext-selection=no exception");
        } catch (UnsupportedOperationException e) {
            System.out.println("edittext-selection=UnsupportedOperationException");
        }

        // The text wall (M5): the four setters the editor reaches in onCreate, and the Editable its
        // getText() hands out. getText() is EditText's own covariant override, so the line below
        // compiles to Landroid/widget/EditText;->getText()Landroid/text/Editable;, the descriptor the
        // app's own bytecode names: the run proves it resolves (docs/DECISIONS.md entry 32).
        field.setRawInputType(0x00020001);
        System.out.println("edittext-rawinputtype=" + Integer.toHexString(field.getInputType()));
        field.setTextIsSelectable(true);
        System.out.println("edittext-selectable=" + field.isTextSelectable());
        field.setTextSize(14.0f);
        field.setTypeface(Typeface.MONOSPACE);
        System.out.println("edittext-typeface=" + (field.getTypeface() == Typeface.MONOSPACE) + ","
                + field.getTypeface().getStyle());
        Typeface bold = Typeface.create(Typeface.SERIF, Typeface.BOLD);
        Typeface mono = Typeface.create("monospace", Typeface.NORMAL);
        System.out.println("typeface-create=" + bold.isBold() + "," + bold.isItalic() + ","
                + (mono == Typeface.MONOSPACE) + "," + Typeface.DEFAULT.getStyle());
        Editable editable = field.getText();
        System.out.println("editable-same=" + (editable == field.getEditableText()));
        System.out.println("editable-length=" + editable.length() + ",first=" + editable.charAt(0));
        editable.replace(0, 5, "hi");
        System.out.println("editable-replace=" + field.getText());
        editable.insert(2, "!");
        System.out.println("editable-insert=" + field.getText());
        editable.append(" there");
        System.out.println("editable-append=" + field.getText());
        editable.delete(0, 3);
        System.out.println("editable-delete=" + field.getText());
        editable.clear();
        System.out.println("editable-clear=" + editable.length());
        editable.append("done");
        System.out.println("editable-text=" + field.getText());
        try {
            editable.replace(0, 99, "x");
            System.out.println("editable-range=no exception");
        } catch (IndexOutOfBoundsException e) {
            System.out.println("editable-range=IndexOutOfBoundsException");
        }

        // Bundle C (written from the docs, no device oracle): the editor's gesture, span, layout and
        // tree-observer references.
        ScaleGestureDetector.SimpleOnScaleGestureListener simple =
                new ScaleGestureDetector.SimpleOnScaleGestureListener();
        ScaleGestureDetector detector = new ScaleGestureDetector(new Ctx(), simple);
        System.out.println("scale-factor=" + detector.getScaleFactor());
        System.out.println("scale-simple=" + simple.onScale(detector) + "," + simple.onScaleBegin(detector));
        try {
            detector.onTouchEvent(MotionEvent.obtain(0, 0, MotionEvent.ACTION_DOWN, 1f, 1f, 0));
            System.out.println("scale-touch=no exception");
        } catch (UnsupportedOperationException e) {
            System.out.println("scale-touch=UnsupportedOperationException");
        }
        System.out.println("span-color=" + Integer.toHexString(new BackgroundColorSpan(0xff112233).getBackgroundColor()));
        try {
            field.getLayout();
            System.out.println("layout=no exception");
        } catch (UnsupportedOperationException e) {
            System.out.println("layout=UnsupportedOperationException");
        }
        ViewTreeObserver observer = field.getViewTreeObserver();
        observer.addOnGlobalLayoutListener(new ViewTreeObserver.OnGlobalLayoutListener() {
            public void onGlobalLayout() {
                System.out.println("observer-called=true");
            }
        });
        observer.addOnScrollChangedListener(new ViewTreeObserver.OnScrollChangedListener() {
            public void onScrollChanged() {
                System.out.println("observer-called=true");
            }
        });
        System.out.println("observer-same=" + (observer == field.getViewTreeObserver()));
    }
}
