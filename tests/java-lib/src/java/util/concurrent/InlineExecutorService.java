package java.util.concurrent;

import java.util.ArrayList;
import java.util.List;

/**
 * Runs each task inside execute(), on the caller's thread. Android's single-thread executor returns
 * from execute() before the task starts; this one does not. That is our choice (DECISIONS entry 35),
 * not measured Android behaviour.
 */
class InlineExecutorService implements ExecutorService {
    private boolean shutdown;

    public void execute(Runnable command) {
        if (command == null) {
            throw new NullPointerException();
        }
        if (shutdown) {
            throw new RejectedExecutionException("executor has been shut down");
        }
        command.run();
    }

    public void shutdown() {
        shutdown = true;
    }

    public List<Runnable> shutdownNow() {
        shutdown = true;
        return new ArrayList<Runnable>();
    }

    public boolean isShutdown() {
        return shutdown;
    }

    public boolean isTerminated() {
        return shutdown;
    }
}
