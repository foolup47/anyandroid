package java.lang;

/**
 * The class Android code names when it puts work on another thread, under the single-thread model
 * docs/DECISIONS.md entry 35 chose and entry 143 records.
 *
 * `start()` does not start a thread. It prints one line naming the Runnable and saying it ran inline on the
 * calling thread, runs it there, and returns when the work is done. Three consequences, each a difference from
 * a device, and each stated rather than left to be discovered:
 *
 *  - A Runnable that waits for another thread to make progress deadlocks: there is no other thread, and
 *    `start()` does not return until the work it started has returned.
 *  - A Runnable that throws sends the throwable up the caller's stack, out of `start()`. On a device it would
 *    go to that thread's uncaught-exception handler and the caller would carry on. It is not caught and
 *    reported here because this VM has no exception handling at all: no `athrow`, no exception table.
 *  - `isAlive()` answers false, always. There is no thread whose liveness this could report, and a flag would
 *    be left stuck at true by a throw, since there is no `finally` to reset it.
 *
 * This is not a `java.lang.Thread` in the sense the name means. It is the class the VM needs in order to run
 * the code an app puts on one, and every use says so in the log rather than leaving a later reader to infer it
 * from the absence of a thread.
 */
public class Thread implements Runnable {
    private final Runnable target;
    private String name;
    private boolean started;

    public Thread() {
        this(null, "main");
    }

    public Thread(Runnable target) {
        this(target, "main");
    }

    public Thread(String name) {
        this(null, name);
    }

    public Thread(Runnable target, String name) {
        this.target = target;
        this.name = name;
    }

    public void run() {
        if (target != null) {
            target.run();
        }
    }

    public void start() {
        started = true;
        System.out.println("thread: " + (target == null ? "this" : target.getClass().getName())
                + " ran inline on the calling thread, not on a thread of its own"
                + " (single-thread model, docs/DECISIONS.md entry 143)");
        run();
    }

    public void join() {
    }

    public void join(long millis) {
    }

    public boolean isAlive() {
        return false;
    }

    public boolean isStarted() {
        return started;
    }

    public String getName() {
        return name;
    }

    public void setName(String name) {
        this.name = name;
    }

    public String toString() {
        return "Thread[" + name + "]";
    }
}
