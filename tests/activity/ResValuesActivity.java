import android.app.Activity;
import android.content.res.Resources;
import android.os.Bundle;

/**
 * String and string-array lookups through the host resource table. No device or emulator oracle:
 * the expected output is what the Android documentation says these calls do, with a fixed table
 * supplied by the host in the test (id 1 a string, id 2 a string array, id 3 missing).
 */
public class ResValuesActivity extends Activity {
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        Resources r = getResources();
        System.out.println("string = " + r.getString(1));
        String[] a = r.getStringArray(2);
        System.out.println("array length = " + a.length);
        for (int i = 0; i < a.length; i = i + 1) System.out.println("item " + i + " = " + a[i]);
        System.out.println("identifier = " + r.getIdentifier("hello", "string", "org.test.res"));
        System.out.println("unknown identifier = " + r.getIdentifier("nope", "string", "org.test.res"));
        try {
            r.getString(3);
            System.out.println("BUG: missing string returned");
        } catch (Resources.NotFoundException e) {
            System.out.println("missing string throws = " + e.getClass().getName());
        }
        try {
            r.getStringArray(1);
            System.out.println("BUG: wrong kind returned");
        } catch (Resources.NotFoundException e) {
            System.out.println("wrong kind throws = " + e.getClass().getName());
        }
    }
}
