package android.view;

/** Simplified SubMenu (written for AnyAndroid, not copied from AOSP): a menu nested in a menu. */
public interface SubMenu extends Menu {
    SubMenu setHeaderTitle(int titleRes);

    SubMenu setHeaderTitle(CharSequence title);

    SubMenu setHeaderIcon(int iconRes);

    MenuItem getItem();

    void clearHeader();
}
