package android.os;

/** Posts work to the UI thread's queue. Written from the public API documentation. */
public class Handler {
    public interface Callback {
        boolean handleMessage(Message msg);
    }

    private final Looper looper;
    private final MessageQueue queue;
    private final Callback callback;

    public Handler() {
        this(Looper.myLooper(), null);
    }

    public Handler(Callback callback) {
        this(Looper.myLooper(), callback);
    }

    public Handler(Looper looper) {
        this(looper, null);
    }

    public Handler(Looper looper, Callback callback) {
        if (looper == null) throw new RuntimeException("Can't create handler inside thread that has not called Looper.prepare()");
        this.looper = looper;
        this.queue = looper.getQueue();
        this.callback = callback;
    }

    public void handleMessage(Message msg) {
    }

    public void dispatchMessage(Message msg) {
        if (msg.callback != null) {
            msg.callback.run();
        } else {
            if (callback != null && callback.handleMessage(msg)) return;
            handleMessage(msg);
        }
    }

    public final Looper getLooper() {
        return looper;
    }

    public final Message obtainMessage() {
        return Message.obtain(this, 0);
    }

    public final Message obtainMessage(int what) {
        return Message.obtain(this, what);
    }

    public final Message obtainMessage(int what, Object obj) {
        return Message.obtain(this, what, obj);
    }

    public final boolean post(Runnable r) {
        return postDelayed(r, 0L);
    }

    public final boolean postDelayed(Runnable r, long delayMillis) {
        return sendMessageDelayed(wrap(r), delayMillis);
    }

    public final boolean postAtTime(Runnable r, long uptimeMillis) {
        return sendMessageAtTime(wrap(r), uptimeMillis);
    }

    private Message wrap(Runnable r) {
        Message m = Message.obtain();
        m.callback = r;
        return m;
    }

    public final boolean sendMessage(Message msg) {
        return sendMessageDelayed(msg, 0L);
    }

    public final boolean sendEmptyMessage(int what) {
        return sendMessageDelayed(Message.obtain(this, what), 0L);
    }

    public final boolean sendEmptyMessageDelayed(int what, long delayMillis) {
        return sendMessageDelayed(Message.obtain(this, what), delayMillis);
    }

    public final boolean sendMessageDelayed(Message msg, long delayMillis) {
        if (delayMillis < 0) delayMillis = 0;
        return sendMessageAtTime(msg, SystemClock.uptimeMillis() + delayMillis);
    }

    public boolean sendMessageAtTime(Message msg, long uptimeMillis) {
        msg.target = this;
        return queue.enqueue(msg, uptimeMillis);
    }

    public final boolean hasMessages(int what) {
        return queue.hasMessages(this, what);
    }

    public final boolean hasCallbacks(Runnable r) {
        return queue.hasCallbacks(this, r);
    }

    public final void removeMessages(int what) {
        queue.removeMessages(this, what);
    }

    public final void removeCallbacks(Runnable r) {
        queue.removeCallbacks(this, r);
    }

    public final void removeCallbacksAndMessages(Object token) {
        queue.removeAll(this);
    }
}
