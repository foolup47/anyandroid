package anyandroid.fixture;

/** The fixture's entry point: prints one line per observation so a row can compare them as text. */
public final class Main {
    private Main() {}

    public static void main(String[] args) {
        // Before any load is attempted, so the symbol message cannot carry a load failure.
        System.out.println("symbol-bare " + NativeProbe.outcome(3, 4));
        System.out.println("library " + NativeProbe.libraryOutcome("definitely_not_here"));
        // After a failed load, so the symbol message must name it.
        System.out.println("symbol-after " + NativeProbe.outcome(3, 4));
        System.out.println("symbol " + NativeProbe.outcome(3, 4));
        System.out.println("direct " + NativeProbe.direct(3, 4));
        System.out.println("byname " + NativeProbe.viaOther(3, 4));
    }
}
