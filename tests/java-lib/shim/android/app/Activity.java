package android.app;

import android.os.Bundle;

public class Activity {
    protected void onCreate(Bundle b) { System.out.println("Activity.onCreate"); }
    public void onStart() { System.out.println("Activity.onStart"); }
    public final void performCreate(Bundle b) { onCreate(b); onStart(); }
    public void finish() { System.out.println("Activity.finish"); }
}
