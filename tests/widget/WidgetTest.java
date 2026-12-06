import android.content.Context;
import android.os.Looper;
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
    }
}
