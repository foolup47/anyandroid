package android.view;

import android.content.Intent;

/**
 * The host's Menu: a plain data structure of items, written for AnyAndroid. Adding, finding and
 * enabling items needs no host seam; anything that has to be drawn or dispatched through a window
 * throws a named message, so an app that needs it fails loudly instead of silently doing nothing.
 */
public class HostMenu implements Menu {
    private static int sNextId = FIRST;

    Item[] mItems = new Item[4];
    int mCount;
    boolean mQwertyMode;

    public HostMenu() {
    }

    public MenuItem add(CharSequence title) {
        return add(NONE, 0, 0, title);
    }

    public MenuItem add(int titleRes) {
        return add(NONE, 0, 0, titleRes);
    }

    public MenuItem add(int groupId, int itemId, int order, CharSequence title) {
        return addItem(new Item(this, groupId, itemId != 0 ? itemId : sNextId++, order, title));
    }

    public MenuItem add(int groupId, int itemId, int order, int titleRes) {
        return add(groupId, itemId, order, (CharSequence) null);
    }

    public SubMenu addSubMenu(CharSequence title) {
        return addSubMenu(NONE, 0, 0, title);
    }

    public SubMenu addSubMenu(int titleRes) {
        return addSubMenu(NONE, 0, 0, titleRes);
    }

    public SubMenu addSubMenu(int groupId, int itemId, int order, CharSequence title) {
        Sub sub = new Sub(this, groupId, itemId != 0 ? itemId : sNextId++, order, title);
        addItem(sub);
        return sub;
    }

    public SubMenu addSubMenu(int groupId, int itemId, int order, int titleRes) {
        return addSubMenu(groupId, itemId, order, (CharSequence) null);
    }

    private Item addItem(Item item) {
        if (mCount == mItems.length) {
            Item[] grown = new Item[mCount * 2];
            System.arraycopy(mItems, 0, grown, 0, mCount);
            mItems = grown;
        }
        mItems[mCount++] = item;
        return item;
    }

    public void removeItem(int id) {
        for (int i = 0; i < mCount; i++) {
            if (mItems[i].mItemId == id) {
                System.arraycopy(mItems, i + 1, mItems, i, mCount - i - 1);
                mCount--;
                mItems[mCount] = null;
                return;
            }
        }
    }

    public void removeGroup(int groupId) {
        for (int i = mCount - 1; i >= 0; i--) {
            if (mItems[i].mGroupId == groupId) removeItem(mItems[i].mItemId);
        }
    }

    public void clear() {
        for (int i = 0; i < mCount; i++) mItems[i] = null;
        mCount = 0;
    }

    public void setGroupVisible(int group, boolean visible) {
        for (int i = 0; i < mCount; i++) {
            if (mItems[i].mGroupId == group) mItems[i].mVisible = visible;
        }
    }

    public void setGroupEnabled(int group, boolean enabled) {
        for (int i = 0; i < mCount; i++) {
            if (mItems[i].mGroupId == group) mItems[i].mEnabled = enabled;
        }
    }

    public boolean hasVisibleItems() {
        for (int i = 0; i < mCount; i++) {
            if (mItems[i].mVisible) return true;
        }
        return false;
    }

    public MenuItem findItem(int id) {
        for (int i = 0; i < mCount; i++) {
            Item item = mItems[i];
            if (item.mItemId == id) return item;
            if (item instanceof Sub) {
                MenuItem nested = ((Sub) item).mMenu.findItem(id);
                if (nested != null) return nested;
            }
        }
        return null;
    }

    public int size() {
        return mCount;
    }

    public MenuItem getItem(int index) {
        return mItems[index];
    }

    /** Nothing to close yet: a menu only becomes visible when the window layer draws one. */
    public void close() {
    }

    public boolean performIdentifierAction(int id, int flags) {
        throw new UnsupportedOperationException(
                "android.view.Menu#performIdentifierAction is not implemented in AnyAndroid (needs the window layer to dispatch a menu item)");
    }

    /** A hint for the window layer, kept as data. */
    public void setQwertyMode(boolean isQwerty) {
        mQwertyMode = isQwerty;
    }

    /** One item of a menu. */
    public static class Item implements MenuItem {
        final HostMenu mOwner;
        int mGroupId;
        int mItemId;
        int mOrder;
        CharSequence mTitle;
        CharSequence mTitleCondensed;
        boolean mVisible = true;
        boolean mEnabled = true;
        boolean mCheckable;
        boolean mChecked;
        int mIconRes;
        int mShowAsAction;
        char mAlphabeticShortcut;
        Intent mIntent;
        OnMenuItemClickListener mListener;

        Item(HostMenu owner, int groupId, int itemId, int order, CharSequence title) {
            mOwner = owner;
            mGroupId = groupId;
            mItemId = itemId;
            mOrder = order;
            mTitle = title;
        }

        public int getItemId() {
            return mItemId;
        }

        public int getGroupId() {
            return mGroupId;
        }

        public int getOrder() {
            return mOrder;
        }

        public MenuItem setTitle(CharSequence title) {
            mTitle = title;
            return this;
        }

        public MenuItem setTitle(int title) {
            mTitle = null;
            return this;
        }

        public CharSequence getTitle() {
            return mTitle;
        }

        public MenuItem setTitleCondensed(CharSequence title) {
            mTitleCondensed = title;
            return this;
        }

        public CharSequence getTitleCondensed() {
            return mTitleCondensed != null ? mTitleCondensed : mTitle;
        }

        public MenuItem setVisible(boolean visible) {
            mVisible = visible;
            return this;
        }

        public boolean isVisible() {
            return mVisible;
        }

        public MenuItem setEnabled(boolean enabled) {
            mEnabled = enabled;
            return this;
        }

        public boolean isEnabled() {
            return mEnabled;
        }

        public MenuItem setCheckable(boolean checkable) {
            mCheckable = checkable;
            return this;
        }

        public boolean isCheckable() {
            return mCheckable;
        }

        public MenuItem setChecked(boolean checked) {
            mChecked = checked;
            return this;
        }

        public boolean isChecked() {
            return mChecked;
        }

        /** The icon is kept as a resource id: drawing it needs the window layer and a drawable. */
        public MenuItem setIcon(int iconRes) {
            mIconRes = iconRes;
            return this;
        }

        public MenuItem setShowAsAction(int actionEnum) {
            mShowAsAction = actionEnum;
            return this;
        }

        public MenuItem setShowAsActionFlags(int actionEnum) {
            mShowAsAction = actionEnum;
            return this;
        }

        public MenuItem setAlphabeticShortcut(char alphaChar) {
            mAlphabeticShortcut = alphaChar;
            return this;
        }

        public char getAlphabeticShortcut() {
            return mAlphabeticShortcut;
        }

        public MenuItem setIntent(Intent intent) {
            mIntent = intent;
            return this;
        }

        public Intent getIntent() {
            return mIntent;
        }

        public MenuItem setOnMenuItemClickListener(OnMenuItemClickListener listener) {
            mListener = listener;
            return this;
        }
    }

    /** A submenu: a menu whose item is itself a menu. */
    public static class Sub extends Item implements SubMenu {
        final HostMenu mMenu = new HostMenu();
        CharSequence mHeaderTitle;
        int mHeaderIconRes;

        Sub(HostMenu owner, int groupId, int itemId, int order, CharSequence title) {
            super(owner, groupId, itemId, order, title);
        }

        public MenuItem add(CharSequence title) {
            return mMenu.add(title);
        }

        public MenuItem add(int titleRes) {
            return mMenu.add(titleRes);
        }

        public MenuItem add(int groupId, int itemId, int order, CharSequence title) {
            return mMenu.add(groupId, itemId, order, title);
        }

        public MenuItem add(int groupId, int itemId, int order, int titleRes) {
            return mMenu.add(groupId, itemId, order, titleRes);
        }

        public SubMenu addSubMenu(CharSequence title) {
            return mMenu.addSubMenu(title);
        }

        public SubMenu addSubMenu(int titleRes) {
            return mMenu.addSubMenu(titleRes);
        }

        public SubMenu addSubMenu(int groupId, int itemId, int order, CharSequence title) {
            return mMenu.addSubMenu(groupId, itemId, order, title);
        }

        public SubMenu addSubMenu(int groupId, int itemId, int order, int titleRes) {
            return mMenu.addSubMenu(groupId, itemId, order, titleRes);
        }

        public void removeItem(int id) {
            mMenu.removeItem(id);
        }

        public void removeGroup(int groupId) {
            mMenu.removeGroup(groupId);
        }

        public void clear() {
            mMenu.clear();
        }

        public void setGroupVisible(int group, boolean visible) {
            mMenu.setGroupVisible(group, visible);
        }

        public void setGroupEnabled(int group, boolean enabled) {
            mMenu.setGroupEnabled(group, enabled);
        }

        public boolean hasVisibleItems() {
            return mMenu.hasVisibleItems();
        }

        public MenuItem findItem(int id) {
            return mMenu.findItem(id);
        }

        public int size() {
            return mMenu.size();
        }

        public MenuItem getItem(int index) {
            return mMenu.getItem(index);
        }

        public void close() {
            mMenu.close();
        }

        public boolean performIdentifierAction(int id, int flags) {
            return mMenu.performIdentifierAction(id, flags);
        }

        public void setQwertyMode(boolean isQwerty) {
            mMenu.setQwertyMode(isQwerty);
        }

        public SubMenu setHeaderTitle(int titleRes) {
            mHeaderTitle = null;
            return this;
        }

        public SubMenu setHeaderTitle(CharSequence title) {
            mHeaderTitle = title;
            return this;
        }

        public SubMenu setHeaderIcon(int iconRes) {
            mHeaderIconRes = iconRes;
            return this;
        }

        public MenuItem getItem() {
            return this;
        }

        public void clearHeader() {
            mHeaderTitle = null;
            mHeaderIconRes = 0;
        }
    }
}
