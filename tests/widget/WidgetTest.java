import android.content.Context;
import android.os.Looper;
import android.view.HostMenu;
import android.view.Menu;
import android.view.MenuItem;
import android.widget.EditText;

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
        try {
            field.setSelection(0);
            System.out.println("edittext-selection=no exception");
        } catch (UnsupportedOperationException e) {
            System.out.println("edittext-selection=UnsupportedOperationException");
        }
    }
}
