package android.app;

import android.content.Context;
import android.os.Looper;

/** The base context the host attaches to every Activity. */
final class HostContext extends Context {
    private final String packageName;

    HostContext(String packageName) {
        this.packageName = packageName;
    }

    public String getPackageName() {
        return packageName;
    }

    public Looper getMainLooper() {
        return Looper.getMainLooper();
    }
}
