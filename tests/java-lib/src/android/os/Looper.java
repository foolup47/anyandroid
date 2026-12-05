package android.os;

/**
 * The message loop of the one UI thread. Unlike Android there is no blocking loop(): the host calls
 * dispatchDue() from its pump (the Win32 message loop later, a test now) and waits itself until the
 * time dispatchDue() returns.
 */
public final class Looper {
    private static final Looper MAIN = new Looper();
    private final MessageQueue queue = new MessageQueue();

    private Looper() {
    }

    public static Looper getMainLooper() {
        return MAIN;
    }

    /** The loop of the calling thread. There is only one thread, so it is always the main looper. */
    public static Looper myLooper() {
        return MAIN;
    }

    public MessageQueue getQueue() {
        return queue;
    }

    public Thread getThread() {
        throw new UnsupportedOperationException("android.os.Looper#getThread: threads are not implemented yet");
    }

    /** Native: true while the host is running the UI thread (always, for now). */
    public static boolean isMainThread() {
        return true;
    }

    /**
     * Deliver every message that is due now, in order. Messages posted by handlers while this runs
     * are delivered too if they are already due. Returns the time (SystemClock.uptimeMillis scale) of
     * the next pending message, or -1 when the queue is empty.
     */
    public static long dispatchDue() {
        MessageQueue q = MAIN.queue;
        while (true) {
            Message m = q.pollDue(SystemClock.uptimeMillis());
            if (m == null) break;
            m.target.dispatchMessage(m);
        }
        return q.nextDueTime();
    }
}
