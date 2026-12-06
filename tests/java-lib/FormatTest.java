import java.util.Locale;

/**
 * String.format's conversions, run the same way on a JVM and on the interpreter with our library as
 * the boot DEX. The JVM is the oracle: every line is what java.util.Formatter documents.
 *
 * One assumption, stated rather than hidden: %d writes the locale's own digits, so a JVM whose
 * default locale uses non-ASCII digits (ar-EG, for one) prints different digits from this project's
 * formatter, which writes ASCII. The CI JVMs are en-US; a run on such a machine fails loudly rather
 * than passing quietly.
 *
 * What is deliberately not here: a conversion this project does not implement. %f throws
 * UnsupportedOperationException in AnyAndroid and formats on a JVM, so printing it would compare two
 * different contracts. docs/DECISIONS.md entry 58 lists the conversions that throw.
 */
public class FormatTest {
    private static void show(String label, String value) {
        // No escaping here: a value with a newline in it prints as two lines on both sides, which
        // is the same comparison, and String.replace is not in this project's library yet.
        System.out.println(label + " = [" + value + "]");
    }

    public static void main(String[] args) {
        show("two ints", String.format("%d,%d", Integer.valueOf(1), Integer.valueOf(1)));
        show("newline", String.format("%d\n%d", Integer.valueOf(12), Integer.valueOf(34)));
        show("string, char, percent", String.format("%s|%c|%%", "abc", Character.valueOf('x')));
        show("width", String.format("[%5s][%-5s]", "ab", "ab"));
        show("zero pad", String.format("[%05d][%-5d]", Integer.valueOf(42), Integer.valueOf(42)));
        show("zero pad negative", String.format("[%05d]", Integer.valueOf(-42)));
        show("precision", String.format("[%.2s]", "abcdef"));
        show("null argument", String.format("[%s]", (Object) null));
        show("long", String.format("%d", Long.valueOf(9000000000L)));
        show("default locale", String.format(Locale.getDefault(), "%d", Integer.valueOf(7)));
    }
}
