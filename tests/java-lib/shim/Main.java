import android.app.Activity;
import android.os.Bundle;

public class Main extends Activity {
    protected void onCreate(Bundle b) {
        super.onCreate(b);
        b.putString("k", "v");
        System.out.println("Main.onCreate " + b.getString("k"));
    }
    public void onStart() { System.out.println("Main.onStart"); }
}

class Shim {
    public static void main(String[] a) {
        Activity x = new Main();
        x.performCreate(new Bundle());
        x.finish();
    }
}
