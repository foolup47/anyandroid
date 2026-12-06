package java.util.concurrent;

/** Thrown by an executor that cannot accept a task. */
public class RejectedExecutionException extends RuntimeException {
    public RejectedExecutionException() {
        super();
    }

    public RejectedExecutionException(String message) {
        super(message);
    }
}
