package android.content;

import android.os.Looper;

/** Simplified: delegates to a base Context the host attaches. */
public class ContextWrapper extends Context {
    Context mBase;

    public ContextWrapper(Context base) {
        mBase = base;
    }

    protected void attachBaseContext(Context base) {
        if (mBase != null) throw new IllegalStateException("Base context already set");
        mBase = base;
    }

    public Context getBaseContext() {
        return mBase;
    }

    public String getPackageName() {
        return mBase.getPackageName();
    }

    public Looper getMainLooper() {
        return mBase.getMainLooper();
    }
}
