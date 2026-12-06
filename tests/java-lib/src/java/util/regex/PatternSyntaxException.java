package java.util.regex;

/**
 * Thrown when a regular expression cannot be compiled. Written from the public API documentation
 * and from behaviour observed on a real JVM, not from OpenJDK source.
 */
public class PatternSyntaxException extends IllegalArgumentException {
    private final String desc;
    private final String pattern;
    private final int index;

    public PatternSyntaxException(String desc, String regex, int index) {
        super(message(desc, regex, index));
        this.desc = desc;
        this.pattern = regex;
        this.index = index;
    }

    private static String message(String desc, String regex, int index) {
        if (regex == null) return desc;
        StringBuilder b = new StringBuilder();
        b.append(desc);
        if (index >= 0) {
            b.append(" near index ");
            b.append(index);
        }
        b.append('\n');
        b.append(regex);
        if (index >= 0) {
            b.append('\n');
            for (int i = 0; i < index && i < regex.length(); i = i + 1) b.append(' ');
            b.append('^');
        }
        return b.toString();
    }

    public String getDescription() {
        return desc;
    }

    public String getPattern() {
        return pattern;
    }

    public int getIndex() {
        return index;
    }
}
