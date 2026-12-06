import android.app.Activity;
import android.content.res.Configuration;
import android.content.res.DisplayMetrics;
import android.content.res.Resources;
import android.os.Bundle;

/**
 * getResources(), Configuration and DisplayMetrics. No device or emulator oracle: the expected
 * output is written from the Android documentation (density is densityDpi/160, scaledDensity tracks
 * density at fontScale 1, getResources returns the same instance every call).
 */
public class ResourcesActivity extends Activity {
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        Resources r = getResources();
        System.out.println("same resources = " + (r == getResources()));
        DisplayMetrics m = r.getDisplayMetrics();
        System.out.println("metrics = " + m.widthPixels + "x" + m.heightPixels + " dpi=" + m.densityDpi
                + " density=" + ((int) (m.density * 100f)) + " scaled=" + ((int) (m.scaledDensity * 100f)));
        Configuration c = r.getConfiguration();
        System.out.println("config = " + c.screenWidthDp + "x" + c.screenHeightDp + " sw=" + c.smallestScreenWidthDp
                + " dpi=" + c.densityDpi + " fontScale=" + ((int) (c.fontScale * 100f)));
        System.out.println("config size mask = " + (c.screenLayout & Configuration.SCREENLAYOUT_SIZE_MASK)
                + " touch=" + c.touchscreen + " keys=" + c.keyboard + " nav=" + c.navigation);
        System.out.println("config toString = " + c);
        System.out.println("metrics toString = " + m);
        m.setToDefaults();
        System.out.println("reset = " + m.densityDpi + " " + ((int) (m.density * 100f)));
        try {
            r.getString(0x7f010001);
            System.out.println("BUG: getString returned");
        } catch (RuntimeException e) {
            // No host table is installed in this test, so the lookup fails as Android's would for an
            // id that is not there: Resources.NotFoundException.
            System.out.println("getString throws = " + (e.getMessage() != null));
        }
    }
}
