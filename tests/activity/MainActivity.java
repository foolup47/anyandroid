import android.app.Activity;
import android.os.Bundle;
import android.os.Handler;
import android.os.Message;
import android.os.SystemClock;

/** Lifecycle order, Handler ordering and delays, removeCallbacks, finish(). No window. */
public class MainActivity extends Activity {
    private Handler handler;

    static void log(String s) {
        System.out.println(s + " @" + SystemClock.uptimeMillis());
    }

    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        log("onCreate saved=" + saved + " pkg=" + getPackageName() + " intent=" + (getIntent() != null));
        handler = new Handler() {
            public void handleMessage(Message m) {
                log("message what=" + m.what + " obj=" + m.obj);
            }
        };
        final Runnable cancelled = new Runnable() {
            public void run() {
                log("BUG: cancelled runnable ran");
            }
        };
        handler.postDelayed(new Runnable() {
            public void run() {
                log("B (delay 50) then finish()");
                finish();
            }
        }, 50);
        handler.postDelayed(cancelled, 30);
        handler.post(new Runnable() {
            public void run() {
                log("A (post)");
                handler.post(new Runnable() {
                    public void run() {
                        log("A2 (posted from A, same time, runs after A)");
                    }
                });
            }
        });
        handler.postDelayed(new Runnable() {
            public void run() {
                log("C (delay 20)");
            }
        }, 20);
        Message m = handler.obtainMessage(7, "payload");
        handler.sendMessageDelayed(m, 20);
        handler.sendEmptyMessageDelayed(8, 40);
        handler.removeCallbacks(cancelled);
        handler.removeMessages(8);
        log("pending 7=" + handler.hasMessages(7) + " 8=" + handler.hasMessages(8));
    }

    protected void onStart() {
        super.onStart();
        log("onStart");
    }

    protected void onResume() {
        super.onResume();
        log("onResume state=" + getLifecycleState());
    }

    protected void onPause() {
        super.onPause();
        log("onPause");
    }

    protected void onStop() {
        super.onStop();
        log("onStop");
    }

    protected void onDestroy() {
        super.onDestroy();
        log("onDestroy finishing=" + isFinishing());
    }
}
