package android.view;

/**
 * Simplified Menu (written for AnyAndroid, not copied from AOSP): the documented methods of the
 * public interface, backed by {@link HostMenu}. Adding and finding items is plain Java; anything
 * that needs the window layer to draw a menu is a named message until that layer exists.
 */
public interface Menu {
    int NONE = 0;
    int FIRST = 1;
    int CATEGORY_CONTAINER = 1;
    int CATEGORY_SYSTEM = 2;
    int CATEGORY_SECONDARY = 3;
    int CATEGORY_ALTERNATIVE = 4;
    int FLAG_APPEND_TO_GROUP = 0x0001;
    int FLAG_PERFORM_NO_CLOSE = 0x0002;
    int FLAG_ALWAYS_PERFORM_CLOSE = 0x0004;

    MenuItem add(CharSequence title);

    MenuItem add(int titleRes);

    MenuItem add(int groupId, int itemId, int order, CharSequence title);

    MenuItem add(int groupId, int itemId, int order, int titleRes);

    SubMenu addSubMenu(CharSequence title);

    SubMenu addSubMenu(int titleRes);

    SubMenu addSubMenu(int groupId, int itemId, int order, CharSequence title);

    SubMenu addSubMenu(int groupId, int itemId, int order, int titleRes);

    void removeItem(int id);

    void removeGroup(int groupId);

    void clear();

    void setGroupVisible(int group, boolean visible);

    void setGroupEnabled(int group, boolean enabled);

    boolean hasVisibleItems();

    MenuItem findItem(int id);

    int size();

    MenuItem getItem(int index);

    void close();

    boolean performIdentifierAction(int id, int flags);

    void setQwertyMode(boolean isQwerty);
}
