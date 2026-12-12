package android.content;

import android.net.Uri;
import android.os.Bundle;
import java.util.ArrayList;

/**
 * Minimal Intent: an action, categories, data, a component and extras. Flags are not implemented.
 *
 * The component is kept as the two strings {@link #Intent(Context, Class)} is given, because this
 * tree has no {@code android.content.ComponentName} yet; {@link #getPackage()} answers the package
 * half. Extras are a {@link Bundle}, made on the first put, because most Intents carry none.
 */
public class Intent {
    private String action;
    private Uri data;
    private final ArrayList<String> categories = new ArrayList<String>();
    /** The package of the component, as {@link #Intent(Context, Class)} filled it, or null. */
    private String mPackage;
    /** The class name of the component, as {@link #Intent(Context, Class)} filled it, or null. */
    private String mClassName;
    /** The extras, or null when nothing was put. */
    private Bundle mExtras;

    public Intent() {
    }

    public Intent(String action) {
        this.action = action;
    }

    /**
     * An Intent naming a class: the package comes from the context and the class name from the class,
     * which is what {@code ComponentName(Context, Class)} does on a real Android. The action is left
     * null, as it is there.
     */
    public Intent(Context packageContext, Class<?> cls) {
        if (packageContext == null) {
            throw new NullPointerException("the context an Intent names a class for is null");
        }
        if (cls == null) {
            throw new NullPointerException("the class an Intent names is null");
        }
        mPackage = packageContext.getPackageName();
        mClassName = cls.getName();
    }

    public String getAction() {
        return action;
    }

    /** The data this Intent carries. The harness launches with none, so this is null, truthfully (DECISIONS entry 41). */
    public Uri getData() {
        return data;
    }

    /** The package of the component this Intent names, or null when it names none. */
    public String getPackage() {
        return mPackage;
    }

    /**
     * The class name of the component this Intent names, or null. A real Intent hands out a
     * ComponentName and has no such method; this tree has no ComponentName yet, so the class half of
     * the component is readable here and the tracker lists the difference.
     */
    public String describeClassName() {
        return mClassName;
    }

    /** Put a string extra, making the extras Bundle on the first one. */
    public Intent putExtra(String name, String value) {
        if (mExtras == null) {
            mExtras = new Bundle();
        }
        mExtras.putString(name, value);
        return this;
    }

    /** The string extra under this name, or null when there is none or it is not a String. */
    public String getStringExtra(String name) {
        return mExtras == null ? null : mExtras.getString(name);
    }

    public Intent setData(Uri data) {
        this.data = data;
        return this;
    }

    public Intent setAction(String action) {
        this.action = action;
        return this;
    }

    public Intent addCategory(String category) {
        if (!categories.contains(category)) {
            categories.add(category);
        }
        return this;
    }

    /** What the host launched with: action, categories, data. Package-private: not framework API. */
    String describeLaunch() {
        StringBuilder sb = new StringBuilder();
        sb.append("action=").append(action).append(" categories=[");
        for (int i = 0; i < categories.size(); i++) {
            if (i > 0) {
                sb.append(", ");
            }
            sb.append(categories.get(i));
        }
        sb.append("] data=").append(data == null ? "none" : data.toString());
        return sb.toString();
    }
}
