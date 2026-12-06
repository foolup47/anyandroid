import android.app.Activity;
import android.os.Bundle;

/** Prints what the host launched it with: a launcher's ACTION_MAIN and no data (DECISIONS entry 44). */
public class IntentActivity extends Activity {
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        System.out.println("action=" + getIntent().getAction() + " data=" + getIntent().getData());
    }
}
