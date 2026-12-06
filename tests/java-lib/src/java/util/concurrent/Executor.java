package java.util.concurrent;

/** An object that runs submitted tasks. See Executors for what "runs" means in AnyAndroid. */
public interface Executor {
    void execute(Runnable command);
}
