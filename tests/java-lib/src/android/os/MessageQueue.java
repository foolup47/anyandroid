package android.os;

/**
 * Messages ordered by delivery time; messages with the same time keep the order they were posted in.
 * Single-threaded: the UI thread is the only thread (an M3 decision), so there is no locking and no
 * blocking next(): the host asks for the due messages and decides how to wait.
 */
public final class MessageQueue {
    private Message head;

    MessageQueue() {
    }

    boolean enqueue(Message m, long when) {
        if (m.target == null) throw new IllegalArgumentException("Message must have a target.");
        m.when = when;
        Message p = head;
        if (p == null || when < p.when) {
            m.next = p;
            head = m;
        } else {
            Message prev = p;
            p = p.next;
            while (p != null && p.when <= when) {
                prev = p;
                p = p.next;
            }
            m.next = p;
            prev.next = m;
        }
        return true;
    }

    /** Removes and returns the first message that is due at `now`, or null. */
    Message pollDue(long now) {
        Message m = head;
        if (m == null || m.when > now) return null;
        head = m.next;
        m.next = null;
        return m;
    }

    /** Delivery time of the first message, or -1 when the queue is empty. */
    long nextDueTime() {
        return head == null ? -1L : head.when;
    }

    boolean hasMessages(Handler h, int what) {
        for (Message m = head; m != null; m = m.next) {
            if (m.target == h && m.callback == null && m.what == what) return true;
        }
        return false;
    }

    boolean hasCallbacks(Handler h, Runnable r) {
        for (Message m = head; m != null; m = m.next) {
            if (m.target == h && m.callback == r) return true;
        }
        return false;
    }

    void removeMessages(Handler h, int what) {
        removeIf(h, what, null, false);
    }

    void removeCallbacks(Handler h, Runnable r) {
        removeIf(h, 0, r, true);
    }

    void removeAll(Handler h) {
        Message prev = null;
        Message p = head;
        while (p != null) {
            Message n = p.next;
            if (p.target == h) {
                if (prev == null) head = n; else prev.next = n;
                p.next = null;
            } else {
                prev = p;
            }
            p = n;
        }
    }

    private void removeIf(Handler h, int what, Runnable r, boolean byCallback) {
        Message prev = null;
        Message p = head;
        while (p != null) {
            Message n = p.next;
            boolean hit = p.target == h && (byCallback ? p.callback == r : (p.callback == null && p.what == what));
            if (hit) {
                if (prev == null) head = n; else prev.next = n;
                p.next = null;
            } else {
                prev = p;
            }
            p = n;
        }
    }
}
