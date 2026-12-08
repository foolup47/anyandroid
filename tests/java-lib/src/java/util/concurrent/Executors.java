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

    /**
     * The same executor as `newSingleThreadExecutor`, whatever the count asked for: there is one thread here,
     * so every task runs on the caller's thread (docs/DECISIONS.md entry 143). It says so every time it is
     * called, because `LiveData#postValue` reaches this factory through androidx's `ArchTaskExecutor` and a log
     * must never read as though a pool of threads had run the work.
     */
    public static ExecutorService newFixedThreadPool(int nThreads) {
        System.out.println("executors: newFixedThreadPool(" + nThreads
                + ") returned an inline executor: each task runs on the calling thread"
                + " (single-thread model, docs/DECISIONS.md entry 143)");
        return new InlineExecutorService();
    }
}
