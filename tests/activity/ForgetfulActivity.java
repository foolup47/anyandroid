import android.app.Activity;
import android.os.Bundle;

/** Forgets super.onCreate(): Android fails the launch with SuperNotCalledException. */
public class ForgetfulActivity extends Activity {
    protected void onCreate(Bundle saved) {
        System.out.println("ForgetfulActivity.onCreate");
    }
}
