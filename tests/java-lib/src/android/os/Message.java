package android.os;

/** A message for a Handler. Written from the public API documentation (no pooling). */
public final class Message {
    public int what;
    public int arg1;
    public int arg2;
    public Object obj;
    Handler target;
    Runnable callback;
    long when;
    Message next;

    public Message() {
    }

    public static Message obtain() {
        return new Message();
    }

    public static Message obtain(Handler h, int what) {
        Message m = new Message();
        m.target = h;
        m.what = what;
        return m;
    }

    public static Message obtain(Handler h, int what, Object obj) {
        Message m = obtain(h, what);
        m.obj = obj;
        return m;
    }

    public Handler getTarget() {
        return target;
    }

    public void setTarget(Handler h) {
        target = h;
    }

    public Runnable getCallback() {
        return callback;
    }

    public long getWhen() {
        return when;
    }

    public void sendToTarget() {
        target.sendMessage(this);
    }

    public String toString() {
        return "{ when=" + when + " what=" + what + (target == null ? "" : "") + " }";
    }
}
