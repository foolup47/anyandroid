package java.util.concurrent;

/**
 * Factory for executors. AnyAndroid has a single UI thread (DECISIONS entry 35), so
 * newSingleThreadExecutor returns an executor that runs each task on the calling thread.
 */
public class Executors {
    private Executors() {}

    public static ExecutorService newSingleThreadExecutor() {
        return new InlineExecutorService();
    }
}
