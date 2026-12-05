package android.content;

import android.os.Looper;

/**
 * Simplified Context (written for AnyAndroid, not copied from AOSP): what the host gives every
 * component. Resources, services, preferences and files are not implemented and throw a named
 * exception, so an app that needs one fails loudly and the tracker lists it.
 */
public abstract class Context {
    public abstract String getPackageName();

    public abstract Looper getMainLooper();

    public Context getApplicationContext() {
        return this;
    }

    public Object getSystemService(String name) {
        throw new UnsupportedOperationException("android.content.Context#getSystemService(" + name + ") is not implemented in AnyAndroid");
    }

    public Object getResources() {
        throw new UnsupportedOperationException("android.content.Context#getResources is not implemented in AnyAndroid (M4)");
    }
}
