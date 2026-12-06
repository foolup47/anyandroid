package java.util.concurrent;

import java.util.List;

/**
 * The shutdown half of ExecutorService. submit, invokeAll, invokeAny and awaitTermination are not
 * declared: they need Future, Callable and TimeUnit, which the editor does not reference.
 */
public interface ExecutorService extends Executor {
    void shutdown();

    List<Runnable> shutdownNow();

    boolean isShutdown();

    boolean isTerminated();
}
