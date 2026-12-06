import android.app.Activity;
import android.os.Bundle;

/** Sets a title the way the editor does: a string the app built. Nothing draws it (DECISIONS entry 46). */
public class TitleActivity extends Activity {
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        setTitle("notes" + ".txt");
    }
}
