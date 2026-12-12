package anyandroid.fixture;

/** The second call path: the native method reached from a class that does not declare it. */
public final class Caller {
    private Caller() {}

    public static int call(int a, int b) {
        return NativeProbe.probeAdd(a, b);
    }
}
