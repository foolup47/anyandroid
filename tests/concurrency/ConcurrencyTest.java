import java.util.List;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.RejectedExecutionException;

/**
 * The executor the editor's launch path asks for. Written from the docs, with no device oracle:
 * Android's single-thread executor runs tasks on a worker; ours runs them on the calling thread
 * (DECISIONS entry 35). This test pins our choice, it does not measure Android's.
 */
public class ConcurrencyTest {
    static String log = "";

    static void p(String k, String v) {
        System.out.println(k + "=" + v);
    }

    static Runnable task(final String s) {
        return new Runnable() {
            public void run() {
                log += s + ";";
            }
        };
    }

    public static void main(String[] args) {
        ExecutorService ex = Executors.newSingleThreadExecutor();
        p("executor-created", String.valueOf(ex != null));
        p("executor-flags", ex.isShutdown() + "," + ex.isTerminated());
        ex.execute(task("a"));
        p("inline-after-execute", log);
        ex.execute(task("b"));
        p("through-executor", log);
        ex.execute(task("c"));
        log = "";
        ex.execute(task("a"));
        ex.execute(task("b"));
        ex.execute(task("c"));
        p("order", log);
        ex.shutdown();
        p("executor-after-shutdown", ex.isShutdown() + "," + ex.isTerminated());
        String r = "none";
        try {
            ex.execute(task("d"));
        } catch (RejectedExecutionException e) {
            r = "RejectedExecutionException";
        }
        p("executor-rejected", r);
        List<Runnable> left = ex.shutdownNow();
        p("executor-shutdownnow", left.size() + "," + log);
    }
}
