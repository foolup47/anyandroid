package android.app;

import android.content.Intent;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.SuperNotCalledException;
import android.view.ContextThemeWrapper;
import android.view.View;
import android.view.ViewHost;

/**
 * Simplified Activity (written for AnyAndroid, not copied from AOSP) with no window yet. The host's
 * pump calls the perform* methods in the order Android does: create, start, resume, then pause,
 * stop, destroy. Like Android, a lifecycle override that forgets super.onX() fails with
 * SuperNotCalledException.
 */
public class Activity extends ContextThemeWrapper {
    static final int INITIALIZING = 0;
    static final int CREATED = 1;
    static final int STARTED = 2;
    static final int RESUMED = 3;
    static final int STOPPED = 4;
    static final int DESTROYED = 5;

    private int state = INITIALIZING;
    private boolean called;
    private boolean finished;
    private String packageName;
    private Handler uiHandler;
    private Intent intent;
    private CharSequence title;

    public Activity() {
    }

    /** Called by the host before onCreate (Android calls attach(...) with many more arguments). */
    public final void attach(String packageName, Intent intent) {
        this.packageName = packageName;
        this.intent = intent;
        attachBaseContext(new HostContext(packageName));
    }

    public void setTitle(CharSequence title) {
        // stored, not drawn: the title is kept on the Activity and nothing draws it yet (the window
        // bar draws no text). Android also calls onTitleChanged, which is not implemented here.
        this.title = title;
    }

    /** What setTitle stored, for the host's log and tests. Package-private: getTitle is not framework API this app calls. */
    CharSequence storedTitle() {
        return title;
    }

    /** Inflates the layout resource as the window's content (the host must have a view tree). */
    public void setContentView(int layoutResID) {
        ViewHost.setContentView(layoutResID);
    }

    public void setContentView(View view) {
        throw new UnsupportedOperationException("android.app.Activity#setContentView(View) is not implemented in AnyAndroid: use a layout resource");
    }

    public View findViewById(int id) {
        return ViewHost.findViewById(id);
    }

    private ActionBar actionBar;

    /**
     * The action bar. The window's theme here is a Material theme with a bar (docs/DECISIONS.md
     * entry 29), so this is never null; without a window the object exists but its host calls throw
     * the named "no window is attached" error, which is what the no-window test mode expects.
     */
    public ActionBar getActionBar() {
        if (actionBar == null) {
            actionBar = new ActionBar();
        }
        return actionBar;
    }

    /**
     * Accepted, and does nothing. AOSP's Activity.invalidateOptionsMenu asks the window to invalidate
     * its options panel, and only when the window has Window.FEATURE_OPTIONS_PANEL
     * (core/java/android/app/Activity.java, read and logged in NOTICE): this shim has no window and
     * no options panel, so the framework's own condition is false and a device would do nothing here
     * either. The editor calls it from TextWatcher.afterTextChanged on the first change, so the call
     * has to return rather than throw. When a menu exists this must invalidate it instead.
     */
    public void invalidateOptionsMenu() {
    }

    public Intent getIntent() {
        return intent;
    }

    public String getPackageName() {
        return packageName;
    }

    public Looper getMainLooper() {
        return Looper.getMainLooper();
    }

    protected void onCreate(Bundle savedInstanceState) {
        called = true;
    }

    protected void onStart() {
        called = true;
    }

    protected void onResume() {
        called = true;
    }

    protected void onPause() {
        called = true;
    }

    protected void onStop() {
        called = true;
    }

    protected void onDestroy() {
        called = true;
    }

    public void finish() {
        finished = true;
    }

    public boolean isFinishing() {
        return finished;
    }

    public boolean isDestroyed() {
        return state == DESTROYED;
    }

    public final void runOnUiThread(Runnable action) {
        if (Looper.isMainThread()) {
            action.run();
        } else {
            if (uiHandler == null) uiHandler = new Handler(Looper.getMainLooper());
            uiHandler.post(action);
        }
    }

    // ----- the host's side: lifecycle transitions ------------------------------------------

    public final void performCreate(Bundle savedInstanceState) {
        check(INITIALIZING, "onCreate");
        called = false;
        onCreate(savedInstanceState);
        mustCall("onCreate");
        state = CREATED;
    }

    public final void performStart() {
        check(CREATED, "onStart");
        called = false;
        onStart();
        mustCall("onStart");
        state = STARTED;
    }

    public final void performResume() {
        check(STARTED, "onResume");
        called = false;
        onResume();
        mustCall("onResume");
        state = RESUMED;
    }

    public final void performPause() {
        check(RESUMED, "onPause");
        called = false;
        onPause();
        mustCall("onPause");
        state = STARTED;
    }

    public final void performStop() {
        check(STARTED, "onStop");
        called = false;
        onStop();
        mustCall("onStop");
        state = STOPPED;
    }

    public final void performDestroy() {
        if (state != STOPPED && state != CREATED) {
            throw new IllegalStateException("Activity cannot be destroyed from state " + state);
        }
        called = false;
        onDestroy();
        mustCall("onDestroy");
        state = DESTROYED;
    }

    /** 0 initializing, 1 created, 2 started, 3 resumed, 4 stopped, 5 destroyed. */
    public final int getLifecycleState() {
        return state;
    }

    private void check(int expected, String what) {
        if (state != expected) {
            throw new IllegalStateException(what + " called in state " + state + ", expected " + expected);
        }
    }

    private void mustCall(String what) {
        if (!called) {
            throw new SuperNotCalledException("Activity {" + packageName + "/" + getClass().getName()
                + "} did not call through to super." + what + "()");
        }
    }
}
