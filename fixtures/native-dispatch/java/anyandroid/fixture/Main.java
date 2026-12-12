package anyandroid.fixture;

/** The fixture's entry point: prints one line per observation so a row can compare them as text. */
public final class Main {
    private Main() {}

    public static void main(String[] args) {
        System.out.println("library " + NativeProbe.libraryOutcome("definitely_not_here"));
        System.out.println("symbol " + NativeProbe.outcome(3, 4));
        System.out.println("direct " + NativeProbe.direct(3, 4));
        System.out.println("byname " + NativeProbe.viaOther(3, 4));
    }
}
