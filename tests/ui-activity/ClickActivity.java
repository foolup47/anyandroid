import android.app.Activity;
import android.os.Bundle;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.widget.Button;
import android.widget.TextView;

/** Inflates the resfix layout, finds views, sets listeners, and logs what the touch dispatch does. */
public class ClickActivity extends Activity {
    static void log(String s) {
        System.out.println(s);
    }

    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        setContentView(0x7f060000);
        final TextView title = (TextView) findViewById(0x7f040001);
        final Button go = (Button) findViewById(0x7f040000);
        log("title=" + title.getText() + " go=" + go.getText());
        log("same wrapper=" + (findViewById(0x7f040000) == go));
        log("missing=" + findViewById(0x7f0400ff));
        ViewGroup root = go.getParent();
        log("children=" + root.getChildCount() + " rootParentIsNull=" + (root.getParent() == null));
        log("go bounds=" + go.getLeft() + "," + go.getTop() + "," + go.getRight() + "," + go.getBottom());
        View third = root.getChildAt(2);
        third.setOnTouchListener(new View.OnTouchListener() {
            public boolean onTouch(View v, MotionEvent e) {
                log("third touch action=" + e.getActionMasked() + " x=" + e.getX() + " y=" + e.getY());
                return false;
            }
        });
        go.setOnClickListener(new View.OnClickListener() {
            int n;

            public void onClick(View v) {
                n++;
                log("click " + n + " on go=" + (v == go));
                title.setText("clicked " + n);
            }
        });
        title.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                log("title clicked");
            }
        });
    }
}
